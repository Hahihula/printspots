use threemf::Mesh;
use crate::config::PrintConfig;
use crate::utils::{PrintObjects};
use crate::mesh::generate_box;
use crate::color::{Filament};

pub fn generate_step1_transmissivity(
    config: &PrintConfig,
    filaments: &[Filament],
    square_size: f32,
    max_test_layers: u32,
) -> PrintObjects {
    let mut objects = PrintObjects::new();
    
    for (f_idx, filament) in filaments.iter().enumerate() {
        let mut black_mesh = Mesh::new();
        let mut color_mesh = Mesh::new();
        
        for layer_count in 0..=max_test_layers {
            let x_offset = layer_count as f32 * square_size;
            // Add a small gap between filament lines
            let y_offset = f_idx as f32 * (square_size + 2.0);
            
            // Generate black base
            generate_box(
                &mut black_mesh.vertices,
                &mut black_mesh.triangles,
                x_offset, y_offset, 0.0,
                square_size, square_size, config.base_thickness,
            );
            
            // Generate color layer
            if layer_count > 0 {
                generate_box(
                    &mut color_mesh.vertices,
                    &mut color_mesh.triangles,
                    x_offset, y_offset, config.base_thickness,
                    square_size, square_size, layer_count as f32 * config.layer_thickness,
                );
            }
        }
        
        objects.add_mesh(black_mesh, &format!("Black Base ({})", filament.name), "#000000");
        objects.add_mesh(color_mesh, &format!("{} ({})", filament.name, filament.color_hex), &filament.color_hex);
    }
    
    objects
}

pub fn generate_step2_combinations(
    config: &PrintConfig,
    filaments: &[Filament],
    usable_layers: &[u32],
    square_size: f32,
) -> PrintObjects {
    let mut objects = PrintObjects::new();
    
    if filaments.is_empty() {
        return objects;
    }

    if filaments.len() == 1 {
        return generate_step1_transmissivity(config, filaments, square_size, usable_layers[0]);
    }

    let f1 = &filaments[0];
    let f2 = &filaments[1];
    let f1_max = usable_layers[0];
    let f2_max = usable_layers[1];
    
    let f3_max = if filaments.len() > 2 { usable_layers[2] } else { 0 };
    let f3 = if filaments.len() > 2 { Some(&filaments[2]) } else { None };

    let mut black_mesh = Mesh::new();
    let mut color1_mesh = Mesh::new();
    let mut color2_mesh = Mesh::new();
    let mut color3_mesh = Mesh::new();

    let grid_gap = 5.0;
    
    for z_layers in 0..=f3_max {
        let grid_y_offset = z_layers as f32 * ((f2_max as f32 + 1.0) * square_size + grid_gap);
        
        for y in 0..=f2_max {
            for x in 0..=f1_max {
                let x_offset = x as f32 * square_size;
                let y_offset = y as f32 * square_size + grid_y_offset;

                // Black base
                generate_box(
                    &mut black_mesh.vertices,
                    &mut black_mesh.triangles,
                    x_offset, y_offset, 0.0,
                    square_size, square_size, config.base_thickness,
                );

                // Color 1
                if x > 0 {
                    generate_box(
                        &mut color1_mesh.vertices,
                        &mut color1_mesh.triangles,
                        x_offset, y_offset, config.base_thickness,
                        square_size, square_size, x as f32 * config.layer_thickness,
                    );
                }

                // Color 2
                if y > 0 {
                    let z_offset = config.base_thickness + (x as f32 * config.layer_thickness);
                    generate_box(
                        &mut color2_mesh.vertices,
                        &mut color2_mesh.triangles,
                        x_offset, y_offset, z_offset,
                        square_size, square_size, y as f32 * config.layer_thickness,
                    );
                }
                
                // Color 3
                if z_layers > 0 {
                    let z_offset = config.base_thickness + (x as f32 * config.layer_thickness) + (y as f32 * config.layer_thickness);
                    generate_box(
                        &mut color3_mesh.vertices,
                        &mut color3_mesh.triangles,
                        x_offset, y_offset, z_offset,
                        square_size, square_size, z_layers as f32 * config.layer_thickness,
                    );
                }
            }
        }
    }

    objects.add_mesh(black_mesh, "Black Base", "#000000");
    objects.add_mesh(color1_mesh, &format!("{} ({})", f1.name, f1.color_hex), &f1.color_hex);
    objects.add_mesh(color2_mesh, &format!("{} ({})", f2.name, f2.color_hex), &f2.color_hex);
    if let Some(f) = f3 {
        objects.add_mesh(color3_mesh, &format!("{} ({})", f.name, f.color_hex), &f.color_hex);
    }

    objects
}
