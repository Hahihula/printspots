use threemf::model::{Mesh};

pub struct NamedMesh {
    pub mesh: Mesh,
    pub name: String,
    pub color_hex: String,
}

/// Slicer settings that apply only between two heights of the object, in mm.
pub struct LayerRange {
    pub min_z: f32,
    pub max_z: f32,
    pub settings: Vec<(String, String)>,
}

pub struct PrintObjects {
    pub meshes: Vec<NamedMesh>,
    /// Slicer settings for the whole object, such as `layer_height`. OrcaSlicer and Bambu Studio
    /// apply them as per-object overrides, so the user's presets stay untouched.
    pub settings: Vec<(String, String)>,
    pub layer_ranges: Vec<LayerRange>,
}

impl PrintObjects {
    pub fn new() -> Self {
        Self { meshes: Vec::new(), settings: Vec::new(), layer_ranges: Vec::new() }
    }

    pub fn set_setting(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        match self.settings.iter_mut().find(|(existing, _)| existing == key) {
            Some(entry) => entry.1 = value,
            None => self.settings.push((key.to_string(), value)),
        }
    }

    pub fn add_mesh(&mut self, mesh: Mesh, name: &str, color_hex: &str) {
        self.meshes.push(NamedMesh {
            mesh,
            name: name.to_string(),
            color_hex: color_hex.to_string(),
        });
    }

    pub fn get_mesh_by_name(&self, name: &str) -> Option<&Mesh> {
        self.meshes.iter().find(|m| m.name == name).map(|m| &m.mesh)
    }

    pub fn get_mesh_by_name_mut(&mut self, name: &str) -> Option<&mut Mesh> {
        self.meshes.iter_mut().find(|m| m.name == name).map(|m| &mut m.mesh)
    }
}