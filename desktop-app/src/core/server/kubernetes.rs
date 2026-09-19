use serde_json::Value;

const DOCUMENT_SEPARATOR: &str = "---WORLD_SERVERS_KUBERNETES---";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct KubernetesInventory {
    pub nodes: Vec<KubernetesNodeResources>,
}

impl KubernetesInventory {
    pub fn total_pods(&self) -> usize {
        self.nodes.iter().map(|node| node.pod_count).sum()
    }

    pub fn total_running_containers(&self) -> usize {
        self.nodes
            .iter()
            .map(|node| node.running_container_count)
            .sum()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct KubernetesNodeResources {
    pub name: String,
    pub pod_count: usize,
    pub running_container_count: usize,
    pub cpu_request_millicores: u64,
    pub cpu_limit_millicores: u64,
    pub memory_request_bytes: u64,
    pub memory_limit_bytes: u64,
    pub allocatable_cpu_millicores: u64,
    pub allocatable_memory_bytes: u64,
}

pub fn collection_command() -> String {
    format!(
        "kubectl get nodes -o json && printf '\\n{}\\n' && kubectl get pods --all-namespaces -o json",
        DOCUMENT_SEPARATOR
    )
}

pub fn parse_inventory(output: &str) -> Result<KubernetesInventory, String> {
    let (nodes_json, pods_json) = output
        .split_once(DOCUMENT_SEPARATOR)
        .ok_or_else(|| "kubectl returned an incomplete Kubernetes inventory".to_string())?;
    let nodes: Value = serde_json::from_str(nodes_json.trim())
        .map_err(|error| format!("Unable to parse Kubernetes nodes: {}", error))?;
    let pods: Value = serde_json::from_str(pods_json.trim())
        .map_err(|error| format!("Unable to parse Kubernetes pods: {}", error))?;

    let mut inventory = KubernetesInventory::default();
    for node in items(&nodes) {
        let name = node.pointer("/metadata/name").and_then(Value::as_str).unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        inventory.nodes.push(KubernetesNodeResources {
            name: name.to_string(),
            allocatable_cpu_millicores: quantity_cpu(
                node.pointer("/status/allocatable/cpu").and_then(Value::as_str).unwrap_or("0"),
            ),
            allocatable_memory_bytes: quantity_memory(
                node.pointer("/status/allocatable/memory").and_then(Value::as_str).unwrap_or("0"),
            ),
            ..Default::default()
        });
    }

    for pod in items(&pods) {
        if matches!(
            pod.pointer("/status/phase").and_then(Value::as_str),
            Some("Succeeded" | "Failed")
        ) {
            continue;
        }
        let Some(node_name) = pod.pointer("/spec/nodeName").and_then(Value::as_str) else {
            continue;
        };
        let Some(node) = inventory.nodes.iter_mut().find(|node| node.name == node_name) else {
            continue;
        };
        node.pod_count += 1;

        let running_names: std::collections::HashSet<&str> = pod
            .pointer("/status/containerStatuses")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|status| status.pointer("/state/running").is_some())
            .filter_map(|status| status.get("name").and_then(Value::as_str))
            .collect();

        if let Some(containers) = pod.pointer("/spec/containers").and_then(Value::as_array) {
            for container in containers {
                let name = container.get("name").and_then(Value::as_str).unwrap_or_default();
                if running_names.contains(name) {
                    node.running_container_count += 1;
                }
                node.cpu_request_millicores += resource_cpu(container, "requests");
                node.cpu_limit_millicores += resource_cpu(container, "limits");
                node.memory_request_bytes += resource_memory(container, "requests");
                node.memory_limit_bytes += resource_memory(container, "limits");
            }
        }
    }

    inventory.nodes.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(inventory)
}

fn items(document: &Value) -> impl Iterator<Item = &Value> {
    document.get("items").and_then(Value::as_array).into_iter().flatten()
}

fn resource_cpu(container: &Value, class: &str) -> u64 {
    container.pointer(&format!("/resources/{}/cpu", class))
        .and_then(Value::as_str).map(quantity_cpu).unwrap_or(0)
}

fn resource_memory(container: &Value, class: &str) -> u64 {
    container.pointer(&format!("/resources/{}/memory", class))
        .and_then(Value::as_str).map(quantity_memory).unwrap_or(0)
}

fn quantity_cpu(quantity: &str) -> u64 {
    if let Some(value) = quantity.strip_suffix('m') {
        return value.parse().unwrap_or(0);
    }
    (quantity.parse::<f64>().unwrap_or(0.0) * 1000.0).round() as u64
}

fn quantity_memory(quantity: &str) -> u64 {
    const UNITS: [(&str, f64); 8] = [
        ("Ki", 1024.0), ("Mi", 1024.0 * 1024.0), ("Gi", 1024.0 * 1024.0 * 1024.0),
        ("Ti", 1024.0_f64.powi(4)), ("K", 1_000.0), ("M", 1_000_000.0),
        ("G", 1_000_000_000.0), ("T", 1_000_000_000_000.0),
    ];
    for (suffix, multiplier) in UNITS {
        if let Some(value) = quantity.strip_suffix(suffix) {
            return (value.parse::<f64>().unwrap_or(0.0) * multiplier).round() as u64;
        }
    }
    quantity.parse::<u64>().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_node_container_counts_and_resources() {
        let output = r#"{"items":[{"metadata":{"name":"node-b"},"status":{"allocatable":{"cpu":"2","memory":"4Gi"}}},{"metadata":{"name":"node-a"},"status":{"allocatable":{"cpu":"1500m","memory":"2048Mi"}}}]}
---WORLD_SERVERS_KUBERNETES---
{"items":[{"spec":{"nodeName":"node-a","containers":[{"name":"web","resources":{"requests":{"cpu":"250m","memory":"128Mi"},"limits":{"cpu":"1","memory":"1Gi"}}},{"name":"sidecar","resources":{}}]},"status":{"containerStatuses":[{"name":"web","state":{"running":{"startedAt":"now"}}},{"name":"sidecar","state":{"waiting":{"reason":"Starting"}}}]}}]}"#;
        let inventory = parse_inventory(output).unwrap();
        assert_eq!(inventory.nodes[0].name, "node-a");
        assert_eq!(inventory.nodes[0].pod_count, 1);
        assert_eq!(inventory.nodes[0].running_container_count, 1);
        assert_eq!(inventory.nodes[0].cpu_request_millicores, 250);
        assert_eq!(inventory.nodes[0].cpu_limit_millicores, 1000);
        assert_eq!(inventory.nodes[0].memory_request_bytes, 128 * 1024 * 1024);
        assert_eq!(inventory.nodes[0].allocatable_cpu_millicores, 1500);
        assert_eq!(inventory.nodes[1].allocatable_memory_bytes, 4 * 1024 * 1024 * 1024);
    }
}
