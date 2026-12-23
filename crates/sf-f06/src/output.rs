//! Collects values into result sets while the file is read.

use sf_model::{GridForce, Id, Location, OutputVector, Quantity, ResultKind, ResultSet};
use std::collections::{BTreeMap, HashMap};

struct Column {
    name: String,
    quantity: Quantity,
    location: Location,
    values: BTreeMap<Id, f64>,
}

#[derive(Default)]
pub struct Set {
    columns: Vec<Column>,
    index: HashMap<String, usize>,
    forces: Vec<GridForce>,
}

impl Set {
    pub fn put(&mut self, name: &str, quantity: Quantity, location: Location, id: Id, value: f64) {
        let i = match self.index.get(name) {
            Some(&i) => i,
            None => {
                self.columns.push(Column {
                    name: name.to_string(),
                    quantity,
                    location,
                    values: BTreeMap::new(),
                });
                self.index.insert(name.to_string(), self.columns.len() - 1);
                self.columns.len() - 1
            }
        };
        if let Some(c) = self.columns.get_mut(i) {
            c.values.insert(id, value);
        }
    }

    pub fn put_force(&mut self, row: GridForce) {
        self.forces.push(row);
    }

    pub fn finish(self, title: String, subcase: Id, kind: ResultKind) -> ResultSet {
        let vectors = self
            .columns
            .into_iter()
            .map(|c| {
                let (ids, values) = c.values.into_iter().unzip();
                OutputVector {
                    name: c.name,
                    quantity: c.quantity,
                    location: c.location,
                    ids,
                    values,
                }
            })
            .collect();
        ResultSet {
            title,
            subcase,
            kind,
            vectors,
            provenance: None,
            grid_forces: self.forces,
        }
    }
}
