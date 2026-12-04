import { reactive } from "vue";
import { invoke } from "@tauri-apps/api/core";

// Optional features the Rust side was built with (see `enabled_features` in src-tauri/src/lib.rs).
// Multi-color needs `yarn tauri dev --features color`; release builds leave it out.
export const features = reactive({ color: false });

export async function loadFeatures() {
  try {
    const enabled = await invoke("enabled_features");
    features.color = enabled.includes("color");
  } catch (e) {
    console.error("Failed to read enabled features", e);
  }
}
