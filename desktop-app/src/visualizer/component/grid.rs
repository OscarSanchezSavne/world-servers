use bevy::{ecs::{component::Component}, math::Vec3};
use uuid::Uuid;


use crate::{core, visualizer};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visualizer::component::cell::Cell;

    #[test]
    fn chooses_nearest_available_cell_and_reuses_released_cell() {
        let cell = |x: f32| Cell { position: Vec3::new(x, 0.0, 0.0), entity: None, asigned: false, uuid: Uuid::new_v4() };
        let mut grid = Grid { cols: 3, rows: 1, matrix_cells: vec![vec![cell(0.0), cell(15.0), cell(30.0)]], expanded: false, positions: vec![(0,0), (0,1), (0,2)] };
        let target = Vec3::new(36.3, -6.8, 0.0);
        let chosen = grid.get_free_cell_near(target).uuid;
        assert_eq!(chosen, grid.matrix_cells[0][2].uuid);
        grid.release_cell(chosen);
        assert_eq!(grid.get_free_cell_near(target).uuid, chosen);
    }

    fn grid(rows: usize, cols: usize) -> Grid {
        let mut cells = Vec::new();
        let mut positions = Vec::new();
        for row in 0..rows {
            let mut row_cells = Vec::new();
            for col in 0..cols {
                positions.push((row, col));
                row_cells.push(Cell {
                    position: Vec3::new(14.85 * col as f32 + if row % 2 == 0 { 0.0 } else { 7.5 }, -9.0 * row as f32, 0.1),
                    entity: None, asigned: false, uuid: Uuid::new_v4(),
                });
            }
            cells.push(row_cells);
        }
        Grid { cols, rows, matrix_cells: cells, expanded: false, positions }
    }

    #[test]
    fn flower_separation_counts_small_hexagons() {
        let origin = Vec3::ZERO;
        // Diagonal flower neighbors touch; horizontal neighbors have room for
        // one unoccupied small hex between their petals.
        assert_eq!(small_hex_distance(origin, Vec3::new(7.5, -9.0, 0.0)), 3);
        assert_eq!(small_hex_distance(origin, Vec3::new(14.85, 0.0, 0.0)), 4);
    }

    #[test]
    fn many_internal_servers_remain_separated_through_grid_expansions() {
        let mut grid = grid(2, 2);
        let mut positions = Vec::new();
        let mut allocated = std::collections::HashSet::new();
        for index in 0..50 {
            // External servers consume cells but do not count as internal
            // flowers; adding them also exercises the free list after expansion.
            if index % 3 == 0 {
                let external = grid.get_free_cell().uuid;
                assert!(allocated.insert(external));
            }
            let cell = grid.get_free_internal_cell(&positions);
            assert!(allocated.insert(cell.uuid), "a grid cell was assigned twice");
            let position = cell.position + Vec3::new(6.3, -6.8, 0.0);
            assert!(positions.iter().all(|other| small_hex_distance(position, *other) >= 4));
            positions.push(position);
        }
        assert!(grid.rows > 2 && grid.cols > 2);
    }

    #[test]
    fn released_external_cell_can_be_used_after_expansion() {
        let mut grid = grid(2, 2);
        let external = grid.get_free_cell().uuid;
        grid.expand_border();
        grid.release_cell(external);
        let target = grid.matrix_cells.iter().flatten().find(|cell| cell.uuid == external).unwrap().position
            + Vec3::new(6.3, -6.8, 0.0);
        assert_eq!(grid.get_free_cell_near(target).uuid, external);
    }

    #[test]
    fn expanding_odd_and_even_grids_preserves_alternating_row_offsets() {
        for initial_rows in [2, 3, 5] {
            let mut grid = grid(initial_rows, 4);
            for _ in 0..4 {
                grid.expand_border();
                for rows in grid.matrix_cells.windows(2) {
                    let x_delta = rows[1][0].position.x - rows[0][0].position.x;
                    let y_delta = rows[1][0].position.y - rows[0][0].position.y;
                    assert!((x_delta.abs() - 7.5).abs() < 0.001, "rows lost their alternating offset: {x_delta}");
                    assert!((y_delta + 9.0).abs() < 0.001);
                    assert_eq!(small_hex_distance(rows[0][0].position, rows[1][0].position), 3);
                }
                for rows in grid.matrix_cells.windows(3) {
                    assert!((rows[0][0].position.x - rows[2][0].position.x).abs() < 0.001);
                }
            }
        }
    }
}

#[derive(Component, Debug)]
pub struct Grid{
    pub cols: usize,
    pub rows: usize,
    pub matrix_cells: Vec<Vec<visualizer::component::cell::Cell>>,
    pub expanded: bool,
    pub positions: Vec<(usize, usize)>,
}
 
impl Grid {
    
    pub fn create() -> Self {

        let mut positions:Vec<(usize, usize)>= Vec::new();
        let count= core::server::manager::Server::get_servers().len() * 8;
        let count= if count < 30 {30}else{count};
        let mut cols= 3;
        let mut rows= 2;

        if count > 6 {
            // alto * (alto + 1) >= count
            // alto = ceil((-1 + sqrt(1 + 4*count)) / 2)
            let discriminant = 1.0 + 4.0 * count as f64;
            rows = ((-1.0 + discriminant.sqrt()) / 2.0).ceil() as usize;
            if rows < 2 {
                rows = 2;
            }
            cols = rows + 1;
        }
        
        let mut matrix_cells:Vec<Vec<visualizer::component::cell::Cell>> = vec![];

        for row in 0..rows {
            let y = (18.0 / 2.0) * row as f32;
            let y = -y;

            let mut elements= Vec::new();
            for col in 0..cols {
                let x = if row % 2 == 0 {
                    9.9 * 1.5 * col as f32
                } else {
                    (9.9 * 1.5 * col as f32) + 7.5
                };

                positions.push((row, col));
                elements.push(visualizer::component::cell::Cell{
                    position: Vec3::new(x, y, 0.1),
                    entity: None,
                    asigned: false,
                    uuid: Uuid::new_v4(),
                });

            }
            matrix_cells.push(elements);
        }

        Self {
            cols, rows, matrix_cells,
            expanded: false, positions
        }

    }


    pub fn expand_border(&mut self) {
        let new_cols = self.cols + 2;
        let new_rows = self.rows + 2;

        //Generate Cols

        for row in self.matrix_cells.iter_mut() {
            
            row.insert(0, visualizer::component::cell::Cell{
                position: Vec3::new(row.first().unwrap().position.x - 14.85, row.first().unwrap().position.y, 0.1),
                entity: None,
                asigned: false,
                uuid: Uuid::new_v4(),
            });
            
            row.push(visualizer::component::cell::Cell{
                position: Vec3::new(row.last().unwrap().position.x + 14.85, row[0].position.y, 0.1),
                entity: None,
                asigned: false,
                uuid: Uuid::new_v4(),
            });
        }

        

        //Generate rows 

        let mut first_row:Vec<visualizer::component::cell::Cell>= Vec::new();
        let mut last_row:Vec<visualizer::component::cell::Cell>= Vec::new();

        let first_item= self.matrix_cells[0][0].position;
        let last_item= self.matrix_cells.last().unwrap()[0].position;
        let second_x_row= self.matrix_cells[1][0].position;
        let penultimate_item = self.matrix_cells[self.matrix_cells.len() - 2][0].position;

        let new_x_first= if first_item.x > second_x_row.x{
            first_item.x - 7.5
        }else{
            first_item.x + 7.5
        };

        
        let new_x_last= if last_item.x > penultimate_item.x {
            last_item.x - 7.5
        } else {
            last_item.x + 7.5
        };

        let first_y= first_item.y + 9.0;
        let last_y= last_item.y + -9.0;
        for col in 0..new_cols {
            first_row.push( visualizer::component::cell::Cell{
                position: Vec3::new(new_x_first + (14.85 * col as f32), first_y, 0.1),
                entity: None,
                asigned: false,
                uuid: Uuid::new_v4(),
            });
            last_row.push( visualizer::component::cell::Cell{
                position: Vec3::new(new_x_last + (14.85 * col as f32), last_y, 0.1),
                entity: None,
                asigned: false,
                uuid: Uuid::new_v4(),
            });
        }
        self.matrix_cells.insert(0, first_row);
        self.matrix_cells.push(last_row);

        self.cols = new_cols;
        self.rows = new_rows;
        self.expanded= true;


        // Expansion shifts every old index by one in both directions. Rebuild
        // the free list instead of keeping stale or duplicate coordinates.
        self.positions.clear();
        for (row, cols) in self.matrix_cells.iter().enumerate() {
            for (col, cell) in cols.iter().enumerate() {
                if !cell.asigned {
                    self.positions.push((
                        row, col
                    ));
                }
            }
        }


    }

    pub fn get_free_cell(&mut self)-> &visualizer::component::cell::Cell
    {
        if self.positions.is_empty() {
            self.expand_border();
        }
        let center = self.matrix_cells[self.rows / 2][self.cols / 2].position + Vec3::new(6.3, -6.8, 0.0);
        self.get_free_cell_near(center)
    }

    /// Place internal flowers with at least one empty hexagon between them.
    /// Each flower occupies the center and its six immediate hex neighbors, so
    /// their centers need a distance of at least four on the small-hex grid.
    pub fn get_free_internal_cell(&mut self, existing: &[Vec3]) -> &visualizer::component::cell::Cell {
        loop {
            let center = self.matrix_cells[self.rows / 2][self.cols / 2].position + Vec3::new(6.3, -6.8, 0.0);
            let best = self.positions.iter().enumerate().filter(|&(_, &(row, col))| {
                let position = self.matrix_cells[row][col].position + Vec3::new(6.3, -6.8, 0.0);
                existing.iter().all(|other| small_hex_distance(position, *other) >= 4)
            }).min_by(|(_, a), (_, b)| {
                let distance = |index: &&(usize, usize)| {
                    let p = self.matrix_cells[index.0][index.1].position + Vec3::new(6.3, -6.8, 0.0);
                    (p.truncate() - center.truncate()).length_squared()
                };
                distance(a).total_cmp(&distance(b)).then_with(|| a.cmp(b))
            }).map(|(index, _)| index);
            if let Some(best) = best {
                let (row, col) = self.positions.swap_remove(best);
                self.matrix_cells[row][col].asigned = true;
                return &self.matrix_cells[row][col];
            }
            self.expand_border();
        }
    }

    /// Choose the closest available cell to a related server, with a stable tie-break.
    pub fn get_free_cell_near(&mut self, target: Vec3) -> &visualizer::component::cell::Cell {
        if self.positions.is_empty() { self.expand_border(); }
        let best = self.positions.iter().enumerate().min_by(|(_, a), (_, b)| {
            let distance = |index: &&(usize, usize)| {
                let p = self.matrix_cells[index.0][index.1].position + Vec3::new(6.3, -6.8, 0.0);
                (p.truncate() - target.truncate()).length_squared()
            };
            distance(a).total_cmp(&distance(b)).then_with(|| a.cmp(b))
        }).map(|(index, _)| index).unwrap();
        let index = self.positions.swap_remove(best);
        self.matrix_cells[index.0][index.1].asigned= true;
        &self.matrix_cells[index.0][index.1]
    }

    /// Release a cell and return its old scene entity so it can be rebuilt cleanly.
    pub fn release_cell(&mut self, uuid: Uuid) -> Option<bevy::prelude::Entity> {
        for (row, cells) in self.matrix_cells.iter_mut().enumerate() {
            if let Some(col) = cells.iter().position(|cell| cell.uuid == uuid && cell.asigned) {
                let cell = &mut cells[col];
                cell.asigned = false;
                let entity = cell.entity.take();
                self.positions.push((row, col));
                return entity;
            }
        }
        None
    }
    

}

/// Convert the flower-center lattice to axial coordinates of the smaller
/// hexagons. Grid rows are 9 units apart and alternate by half a column.
fn small_hex_distance(a: Vec3, b: Vec3) -> i32 {
    let q = ((a.x - b.x) / (14.85 / 2.0)).round() as i32 * 2;
    let r = ((a.y - b.y) / 9.0).round() as i32 * 2 - q / 2;
    q.abs().max(r.abs()).max((q + r).abs())
}
