use std::{collections::{HashMap, HashSet}, sync::{atomic::{AtomicU64, Ordering}, mpsc, Arc, Mutex}, time::{Duration, Instant}};

use bevy::prelude::*;

use crate::visualizer;
use visualizer::component::package_data::RawPackage;

// This queue feeds only the animation; dropping an event does not change captured data.
const CHANNEL_CAPACITY: usize = 4096;
const MAX_PER_CATEGORY: usize = 30;
// Only IPs represented in the scene are tracked, with a hard upper bound.
const MAX_TRACKED_EXTERNALS: usize = 16_384;

#[derive(Clone)]
pub struct PackageSender {
    tx: mpsc::SyncSender<RawPackage>,
    dropped: Arc<AtomicU64>,
    activity: Arc<Mutex<HashMap<String, Instant>>>,
}

impl PackageSender {
    pub fn record_activity(&self, packet: &crate::ui::utilities::TcpdumpPacket) {
        let peer = if packet.inbound { &packet.src_ip } else { &packet.dst_ip };
        if let Some(last_seen) = self.activity.lock().unwrap().get_mut(peer) {
            *last_seen = Instant::now();
        }
    }

    // Never block the capture thread when rendering cannot keep up.
    pub fn send(&self, package: RawPackage) -> Result<(), mpsc::SendError<RawPackage>> {
        // Track only existing external servers; a full animation queue must not
        // make a busy server look idle. Unseen IPs cannot grow this map.
        self.record_activity(&package.package_data);
        match self.tx.try_send(package) {
            Ok(()) => Ok(()),
            Err(mpsc::TrySendError::Full(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            Err(mpsc::TrySendError::Disconnected(package)) => Err(mpsc::SendError(package)),
        }
    }
}

#[derive(Resource)]
pub struct PackageDataQueue {
    packages: Vec<RawPackage>,
    pub tx: PackageSender,
    pub rx: Mutex<mpsc::Receiver<RawPackage>>,
    dropped: Arc<AtomicU64>,
    activity: Arc<Mutex<HashMap<String, Instant>>>,
    pub visuals: visualizer::entity::package_data_entity::PackageVisuals,
}

impl Default for PackageDataQueue {
    fn default() -> Self {
        let (tx, rx) = mpsc::sync_channel(CHANNEL_CAPACITY);
        let dropped = Arc::new(AtomicU64::new(0));
        let activity = Arc::new(Mutex::new(HashMap::new()));
        Self {
            packages: Vec::new(),
            tx: PackageSender { tx, dropped: dropped.clone(), activity: activity.clone() },
            rx: Mutex::new(rx),
            dropped,
            activity,
            visuals: Default::default(),
        }
    }
}

impl PackageDataQueue {
    /// Number of animation events omitted due to queue or category limits.
    pub fn dropped_count(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Begin watching an external peer before adding it to the scene.
    pub fn watch_external(&self, ip: &str) -> bool {
        let mut activity = self.activity.lock().unwrap();
        if activity.contains_key(ip) { return true; }
        if activity.len() >= MAX_TRACKED_EXTERNALS {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        activity.insert(ip.to_owned(), Instant::now());
        true
    }

    #[cfg(test)]
    pub(crate) fn age_external_for_test(&self, ip: &str, age: Duration) {
        self.activity.lock().unwrap().insert(ip.to_owned(), Instant::now() - age);
    }

    /// Atomically remove idle or no-longer-visible peers from the watch list.
    pub fn expire_external(&self, existing: &HashSet<&str>, timeout: Duration) -> HashSet<String> {
        let now = Instant::now();
        let mut expired = HashSet::new();
        self.activity.lock().unwrap().retain(|ip, last_seen| {
            if !existing.contains(ip.as_str()) { return false; }
            if now.saturating_duration_since(*last_seen) >= timeout {
                expired.insert(ip.clone());
                false
            } else { true }
        });
        expired
    }

    pub fn add(&mut self, raw_package: RawPackage) {
        let count = self.packages.iter().filter(|package| {
            package.server_uuid == raw_package.server_uuid
                && package.package_data.inbound == raw_package.package_data.inbound
                && package.package_data.internal == raw_package.package_data.internal
        }).count();
        if count < MAX_PER_CATEGORY {
            self.packages.push(raw_package);
        } else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn take(&mut self) -> Vec<RawPackage> {
        std::mem::take(&mut self.packages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::utilities::TcpdumpPacket;
    use uuid::Uuid;

    fn packet() -> RawPackage {
        RawPackage { server_uuid: Uuid::nil(), package_data: TcpdumpPacket {
            src_ip: "192.0.2.1".into(), dst_ip: "192.0.2.2".into(), size: 100,
            inbound: false, internal: Some(false),
        }}
    }

    #[test]
    fn full_channel_drops_without_blocking_and_counts_drops() {
        let queue = PackageDataQueue::default();
        for _ in 0..CHANNEL_CAPACITY + 3 { queue.tx.send(packet()).unwrap(); }
        assert_eq!(queue.dropped_count(), 3);
        assert_eq!(queue.rx.lock().unwrap().try_iter().count(), CHANNEL_CAPACITY);
    }

    #[test]
    fn full_channel_still_updates_watched_peer_activity() {
        let queue = PackageDataQueue::default();
        assert!(queue.watch_external("192.0.2.2"));
        for _ in 0..CHANNEL_CAPACITY { queue.tx.send(packet()).unwrap(); }
        queue.activity.lock().unwrap().insert("192.0.2.2".into(), Instant::now() - Duration::from_secs(301));
        queue.tx.send(packet()).unwrap();
        assert_eq!(queue.dropped_count(), 1);
        let existing = HashSet::from(["192.0.2.2"]);
        assert!(queue.expire_external(&existing, Duration::from_secs(300)).is_empty());
        queue.activity.lock().unwrap().insert("192.0.2.2".into(), Instant::now() - Duration::from_secs(301));
        assert!(queue.expire_external(&existing, Duration::from_secs(300)).contains("192.0.2.2"));
    }

    #[test]
    fn unobserved_ips_do_not_grow_the_activity_map() {
        let queue = PackageDataQueue::default();
        queue.tx.send(packet()).unwrap();
        assert!(queue.activity.lock().unwrap().is_empty());
    }

    #[test]
    fn watch_list_is_bounded_and_prunes_removed_servers() {
        let queue = PackageDataQueue::default();
        for i in 0..MAX_TRACKED_EXTERNALS {
            assert!(queue.watch_external(&format!("peer-{i}")));
        }
        assert!(!queue.watch_external("overflow"));
        assert_eq!(queue.dropped_count(), 1);
        let existing = HashSet::from(["peer-0"]);
        assert!(queue.expire_external(&existing, Duration::from_secs(300)).is_empty());
        assert_eq!(queue.activity.lock().unwrap().len(), 1);
        assert!(queue.watch_external("overflow"));
    }

    #[test]
    fn animation_category_limit_is_counted() {
        let mut queue = PackageDataQueue::default();
        for _ in 0..MAX_PER_CATEGORY + 2 { queue.add(packet()); }
        assert_eq!(queue.dropped_count(), 2);
        assert_eq!(queue.take().len(), MAX_PER_CATEGORY);
    }
}
