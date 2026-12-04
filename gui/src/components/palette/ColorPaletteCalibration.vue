<template>
  <div class="container dark-theme">
    <h1>Multi-Filament Color Calibration</h1>
    <p class="subtitle">Calibrate how different filaments mix together</p>

    <div class="filament-setup section">
      <h3>1. Setup Filaments</h3>
      <div class="filament-grid">
        <div v-for="(filament, index) in filaments" :key="index" class="filament-card">
          <div class="card-header">
            <span class="filament-index">#{{ index + 1 }}</span>
            <input v-model="filament.name" placeholder="Filament Name" class="flat-input">
            <button @click="removeFilament(index)" class="btn-icon">×</button>
          </div>
          <div class="card-body">
            <div class="field">
              <label>Default Hex:</label>
              <input type="color" v-model="filament.color_hex" class="color-swatch">
            </div>
            <div class="field">
              <label>Max Layers:</label>
              <input type="number" v-model.number="filament.maxLayers" min="1" max="15" class="num-input">
            </div>
          </div>
        </div>
        <button v-if="filaments.length < 3" @click="addFilament" class="add-btn">+ Add Filament</button>
      </div>
    </div>

    <Uploader :has-image="!!imageUrl" @file-selected="loadImage" />

    <div v-if="imageUrl" class="instructions section highlight">
      <h3>Alignment Instructions</h3>
      <div class="instruction-grid">
        <div class="instruction-item">
          <span class="icon">📍</span>
          <div>
            <strong>1. Top-Left Origin</strong>
            <p>Align the grid's top-left corner with the <b>0-layer square</b> of the first calibration slice.</p>
          </div>
        </div>
        <div class="instruction-item">
          <span class="icon">📏</span>
          <div>
            <strong>2. Scale & Rotation</strong>
            <p>Adjust scale so the grid matches all squares. The grid grows right (Filament 1) and down (Filament 2).</p>
          </div>
        </div>
        <div v-if="filaments.length > 2" class="instruction-item special">
          <span class="icon">📑</span>
          <div>
            <strong>3. Multi-Slice Stacking</strong>
            <p>For 3 filaments, slices are stacked <b>vertically</b> with a gap. Align the whole set accordingly.</p>
          </div>
        </div>
      </div>
    </div>

    <div v-if="imageUrl" class="main-content">
      <div class="image-section">
        <div class="toolbar-and-filters">
          <ImageToolbar @rotate-left="rotateLeft" @rotate-right="rotateRight" @flip-horizontal="flipHorizontal"
            @flip-vertical="flipVertical" />
          
          <div class="white-balance-controls">
            <button @click="autoWhiteBalance" class="btn btn-secondary">🎨 Auto WB</button>
            <button @click="activateWhiteBalancePicker" class="btn btn-secondary" 
                    :class="{ 'active': isWhiteBalancePickerActive }">
              ⚪ Set WB
            </button>
            <button @click="resetFilters" class="btn btn-secondary">🔄 Reset</button>
          </div>
        </div>

        <Grid ref="grid" :image-url="imageUrl" :transformed-image-url="transformedImageUrl" :grid-ready="gridReady"
          :grid-cells="gridCells" :colors="colors" :grid-offset="gridOffset" :grid-scale="gridScale"
          :is-eyedropper-active="isEyedropperActive" :is-white-balance-picker-active="isWhiteBalancePickerActive"
          :hide-grid="isEyedropperActive || isWhiteBalancePickerActive" @image-load="onImageLoad"
          @pick-color="pickColorFromGrid" @update-grid-offset="updateGridOffset" @update-grid-scale="updateGridScale"
          @auto-detect-grid="autoDetectGrid" @pick-color-with-eyedropper="pickColorWithEyedropper"
          @pick-white-balance-pixel="pickWhiteBalancePixel" />
      </div>

      <div class="sidebar">
        <div class="palette-info section">
          <h3>Palette Progress</h3>
          <div class="stats">
             {{ pickedCount }} / {{ totalGridCells }} points calibrated
          </div>
          <div class="actions">
            <button @click="autoPick" class="btn btn-primary">Auto-Pick All</button>
            <button @click="clearColors" class="btn btn-secondary">Clear</button>
          </div>
          <div class="actions" style="margin-top: 12px;">
             <button @click="generateCalibrationGrid" class="btn btn-secondary full-width">📐 Generate Calibration 3MF</button>
          </div>
        </div>

        <div class="extraction-settings section">
          <h3>Extraction Settings</h3>
          <div class="field">
            <label class="checkbox-label">
              <input type="checkbox" v-model="skipSimilarColors"> Skip similar colors
            </label>
          </div>
          <div class="field">
            <label class="checkbox-label">
              <input type="checkbox" v-model="baseIsBlack"> Base is black
            </label>
          </div>
          <div class="field">
            <label>Max Palette Size:</label>
            <input type="number" v-model.number="maxPaletteSize" min="2" max="50" class="num-input">
          </div>
          <p class="hint">Reduces redundant points and caps total recipes.</p>
        </div>

        <div class="save-section section">
          <label>Palette Name</label>
          <input v-model="paletteName" placeholder="e.g. PLA_Colors_1" class="flat-input">
          <button @click="savePalette" :disabled="!paletteName || pickedCount === 0" class="btn btn-success full-width">
            Save Multi-Filament Palette
          </button>
        </div>
        
        <div class="debug-output section">
           <h3>Recipe Preview</h3>
           <div v-if="selectedRecipe" class="recipe-display">
              <div v-for="(layers, fIdx) in selectedRecipe.layers" :key="fIdx">
                 {{ filaments[fIdx]?.name || 'Filament '+fIdx }}: {{ layers }} layers
              </div>
           </div>
           <div v-else class="hint">Click a grid square to see recipe</div>
        </div>
      </div>
    </div>
  </div>
</template>

<script>
import { invoke } from '@tauri-apps/api/core';
import Uploader from './Uploader.vue';
import ImageToolbar from './ImageToolbar.vue';
import Grid from './Grid.vue';

export default {
  name: 'ColorPaletteCalibration',
  components: {
    Uploader,
    ImageToolbar,
    Grid
  },
  data() {
    return {
      filaments: [
        { name: 'Filament 1', color_hex: '#0000FF', maxLayers: 4 },
        { name: 'Filament 2', color_hex: '#FFFF00', maxLayers: 4 }
      ],
      paletteName: '',
      imageUrl: null,
      transformedImageUrl: null,
      colors: {}, // Key: JSON string of recipe, Value: [r,g,b]
      selectedRecipe: null,
      gridReady: false,
      gridOffset: { x: 0, y: 0 },
      gridScale: 1.0,
      isEyedropperActive: false,
      isWhiteBalancePickerActive: false,
      imageFilters: {
        rotation: 0,
        flippedH: false,
        flippedV: false,
        wb: { r: 1.0, g: 1.0, b: 1.0 }
      },
      skipSimilarColors: true,
      maxPaletteSize: 15,
      baseIsBlack: true
    };
  },
  computed: {
    totalGridCells() {
       if (this.filaments.length < 2) return 0;
       let total = (this.filaments[0].maxLayers + 1) * (this.filaments[1].maxLayers + 1);
       if (this.filaments.length > 2) {
         total *= (this.filaments[2].maxLayers + 1);
       }
       return total;
    },
    pickedCount() {
      return Object.keys(this.colors).length;
    },
    gridCells() {
      if (!this.gridReady || this.filaments.length < 2) return [];
      
      const img = this.$refs.grid?.$refs.calibrationImage;
      if (!img) return [];

      const f1_steps = this.filaments[0].maxLayers + 1;
      const f2_steps = this.filaments[1].maxLayers + 1;
      const f3_steps = this.filaments.length > 2 ? this.filaments[2].maxLayers + 1 : 1;
      
      const gridWidth = img.width * this.gridScale;
      // We assume the user aligns the first grid's top-left.
      // The total width is determined by F1.
      // The height is determined by F2 and F3.
      
      const cellWidth = gridWidth / f1_steps;
      // We need to estimate cellHeight. Usually it's square.
      // Let's assume the scale applies to both axes.
      const cellHeight = cellWidth;
      
      const GRID_GAP_MM = 5.0;
      const SQUARE_SIZE_MM = 7.0; // From backend default
      const gapRatio = GRID_GAP_MM / SQUARE_SIZE_MM;
      const cellGap = cellHeight * gapRatio;

      const cells = [];
      for (let z = 0; z < f3_steps; z++) {
        const gridYOffset = z * (f2_steps * cellHeight + cellGap);
        
        for (let y = 0; y < f2_steps; y++) {
          for (let x = 0; x < f1_steps; x++) {
            const layers = [x, y];
            if (this.filaments.length > 2) layers.push(z);
            
            const recipe = { layers: layers };
            const label = layers.join(',');
            
            cells.push({
              row: z * f2_steps + y,
              col: x,
              x: x * cellWidth + this.gridOffset.x,
              y: y * cellHeight + gridYOffset + this.gridOffset.y,
              width: cellWidth,
              height: cellHeight,
              layerIndex: label,
              recipe: recipe
            });
          }
        }
      }
      return cells;
    }
  },
  methods: {
    addFilament() {
      this.filaments.push({ name: 'New Filament', color_hex: '#FFFFFF', maxLayers: 4 });
    },
    removeFilament(index) {
      if (this.filaments.length > 1) {
        this.filaments.splice(index, 1);
      }
    },
    loadImage(file) {
      const reader = new FileReader();
      reader.onload = (e) => {
        this.imageUrl = e.target.result;
        this.transformedImageUrl = null;
        this.colors = {};
        this.gridReady = false;
        this.imageFilters = {
          rotation: 0, flippedH: false, flippedV: false,
          wb: { r: 1.0, g: 1.0, b: 1.0 }
        };
        this.$nextTick(() => this.autoWhiteBalance());
      };
      reader.readAsDataURL(file);
    },
    onImageLoad() {
      this.gridReady = true;
    },
    updateGridOffset({ axis, value }) {
      this.gridOffset[axis] = value;
    },
    updateGridScale(value) {
      this.gridScale = value;
    },
    autoDetectGrid() {
      this.gridOffset = { x: 10, y: 10 };
      this.gridScale = 0.95;
    },
    async pickColorFromGrid(cell) {
       this.selectedRecipe = cell.recipe;
       await this.sampleColor(cell);
    },
    sampleColor(cell) {
      return new Promise((resolve) => {
        if (this.baseIsBlack && cell.recipe.layers.every(l => l === 0)) {
          this.colors[cell.layerIndex] = [0, 0, 0];
          resolve();
          return;
        }

        const canvas = document.createElement('canvas');
        const ctx = canvas.getContext('2d');
        const img = this.$refs.grid?.$refs.calibrationImage;
        if (!img) { resolve(); return; }

        const imgSource = new Image();
        imgSource.onload = () => {
          canvas.width = imgSource.width;
          canvas.height = imgSource.height;
          ctx.drawImage(imgSource, 0, 0);

          const scaleX = imgSource.width / img.width;
          const scaleY = imgSource.height / img.height;

          const centerX = (cell.x + cell.width / 2) * scaleX / this.gridScale;
          const centerY = (cell.y + cell.height / 2) * scaleY / this.gridScale;

          const sampleSize = 10;
          const imageData = ctx.getImageData(
            Math.max(0, centerX - sampleSize / 2),
            Math.max(0, centerY - sampleSize / 2),
            sampleSize,
            sampleSize
          );

          const data = imageData.data;
          let r = 0, g = 0, b = 0, count = 0;
          for (let i = 0; i < data.length; i += 4) {
            r += data[i]; g += data[i + 1]; b += data[i + 2];
            count++;
          }

          this.colors[cell.layerIndex] = [Math.round(r/count), Math.round(g/count), Math.round(b/count)];
          
          if (this.skipSimilarColors && Object.keys(this.colors).length > this.maxPaletteSize) {
             this.deduplicateColors();
          }
          resolve();
        };
        imgSource.src = this.transformedImageUrl || this.imageUrl;
      });
    },
    async autoPick() {
      for (const cell of this.gridCells) {
        await this.sampleColor(cell);
      }
      this.deduplicateColors();
    },
    clearColors() {
      this.colors = {};
    },
    async generateCalibrationGrid() {
      try {
        const filaments = this.filaments.map(f => ({
          brand: f.name,
          color: f.name,
          material: 'PLA',
          transmissivity: f.transmissivity || 1.0
        }));

        const settings = {
          filaments,
          base_thickness: 1.0,
          layer_thickness: 0.1,
          square_size: 7.0,
          max_layers: 0 // Will be overridden by usable_layers in backend if needed
        };
        
        // Pass usable_layers for each filament
        settings.max_layers = Math.max(...this.filaments.map(f => f.maxLayers));
        const usable_layers = this.filaments.map(f => f.maxLayers);

        const profiles = await invoke('get_printer_profiles');
        const profile = profiles[0] || { name: 'Default' };

        // We need to update generate_color_calibration to take usable_layers? 
        // Actually, let's just make it handle the array in Rust.
        const path = await invoke('generate_color_calibration', { 
          profile, 
          settings: { ...settings, usable_layers } 
        });
        alert('Calibration 3MF generated at: ' + path);
      } catch (e) {
        alert('Failed to generate calibration: ' + e);
      }
    },
    colorDifference(color1, color2) {
      const [r1, g1, b1] = color1;
      const [r2, g2, b2] = color2;
      const rMean = (r1 + r2) / 2;
      const deltaR = r1 - r2;
      const deltaG = g1 - g2;
      const deltaB = b1 - b2;
      const weightR = 2 + rMean / 256;
      const weightG = 4.0;
      const weightB = 2 + (255 - rMean) / 256;
      return Math.sqrt(weightR * deltaR * deltaR + weightG * deltaG * deltaG + weightB * deltaB * deltaB);
    },
    deduplicateColors() {
      const SIMILARITY_THRESHOLD = 15;
      const recipeKeys = Object.keys(this.colors);
      if (recipeKeys.length < 2) return;

      const toRemove = new Set();

      // Helper to get total layer count from layerIndex string
      const getLayerCount = (key) => {
        const parts = key.split('-').map(Number);
        return parts.reduce((a, b) => a + b, 0);
      };

      // Deduplicate similar colors - prefer keeping lower layer count
      if (this.skipSimilarColors) {
        for (let i = 0; i < recipeKeys.length; i++) {
          if (toRemove.has(recipeKeys[i])) continue;
          for (let j = i + 1; j < recipeKeys.length; j++) {
            if (toRemove.has(recipeKeys[j])) continue;

            const diff = this.colorDifference(this.colors[recipeKeys[i]], this.colors[recipeKeys[j]]);
            if (diff < SIMILARITY_THRESHOLD) {
              // Keep the one with lower total layer count
              const layersI = getLayerCount(recipeKeys[i]);
              const layersJ = getLayerCount(recipeKeys[j]);
              if (layersJ < layersI) {
                toRemove.add(recipeKeys[j]);
              } else {
                toRemove.add(recipeKeys[i]);
              }
            }
          }
        }
      }

      // Apply removals
      toRemove.forEach(key => delete this.colors[key]);

      // Cap palette size if still too large
      let remainingKeys = Object.keys(this.colors);
      if (remainingKeys.length > this.maxPaletteSize) {
        // Simple strategy: remove the most recently added or just excess?
        // Let's just keep first N for consistency.
        for (let i = this.maxPaletteSize; i < remainingKeys.length; i++) {
           delete this.colors[remainingKeys[i]];
        }
      }
    },
    async savePalette() {
      const recipes = [];
      for (const cell of this.gridCells) {
        if (this.colors[cell.layerIndex]) {
          recipes.push({
            recipe: cell.recipe,
            color: this.colors[cell.layerIndex]
          });
        }
      }

      const filaments = this.filaments.map(f => ({
        name: f.name,
        color_hex: f.color_hex,
        transmissivity: f.transmissivity || 1.0
      }));

      const data = {
        filaments,
        recipes,
        id: null
      };

      try {
        const path = await invoke('save_multi_filament_palette', { data, name: this.paletteName });
        alert('Palette saved to: ' + path);
      } catch (e) {
        alert('Failed to save palette: ' + e);
      }
    },
    // Filter methods (adapted from GrayscaleCalibration)
    applyImagePipeline() {
      if (!this.imageUrl) return;
      const img = new Image();
      img.onload = () => {
        const canvas = document.createElement('canvas');
        const ctx = canvas.getContext('2d');
        if (this.imageFilters.rotation % 180 === 90) {
          canvas.width = img.height; canvas.height = img.width;
        } else {
          canvas.width = img.width; canvas.height = img.height;
        }
        ctx.save();
        ctx.translate(canvas.width / 2, canvas.height / 2);
        ctx.rotate((this.imageFilters.rotation * Math.PI) / 180);
        ctx.scale(this.imageFilters.flippedH ? -1 : 1, this.imageFilters.flippedV ? -1 : 1);
        ctx.drawImage(img, -img.width / 2, -img.height / 2);
        ctx.restore();
        const wb = this.imageFilters.wb;
        if (wb.r !== 1.0 || wb.g !== 1.0 || wb.b !== 1.0) {
          const imageData = ctx.getImageData(0, 0, canvas.width, canvas.height);
          const data = imageData.data;
          for (let i = 0; i < data.length; i += 4) {
            data[i] = Math.min(255, Math.max(0, Math.round(data[i] * wb.r)));
            data[i + 1] = Math.min(255, Math.max(0, Math.round(data[i + 1] * wb.g)));
            data[i + 2] = Math.min(255, Math.max(0, Math.round(data[i + 2] * wb.b)));
          }
          ctx.putImageData(imageData, 0, 0);
        }
        this.transformedImageUrl = canvas.toDataURL('image/png');
      };
      img.src = this.imageUrl;
    },
    autoWhiteBalance() {
      const img = new Image();
      img.onload = () => {
        const canvas = document.createElement('canvas');
        const ctx = canvas.getContext('2d');
        canvas.width = 500; canvas.height = (500 / img.width) * img.height;
        ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
        const data = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
        let rSum = 0, gSum = 0, bSum = 0, count = 0;
        for (let i = 0; i < data.length; i += 40) {
          rSum += data[i]; gSum += data[i+1]; bSum += data[i+2];
          count++;
        }
        const rAvg = rSum/count, gAvg = gSum/count, bAvg = bSum/count;
        const avg = (rAvg+gAvg+bAvg)/3;
        this.imageFilters.wb = { r: avg/rAvg, g: avg/gAvg, b: avg/bAvg };
        this.applyImagePipeline();
      };
      img.src = this.imageUrl;
    },
    activateWhiteBalancePicker() { this.isWhiteBalancePickerActive = true; },
    pickWhiteBalancePixel(event) {
      if (!this.isWhiteBalancePickerActive || !this.imageUrl) return;

      const img = this.$refs.grid?.$refs.calibrationImage;
      if (!img) return;

      const canvas = document.createElement('canvas');
      const ctx = canvas.getContext('2d');
      const imgSource = new Image();
      
      imgSource.onload = () => {
        canvas.width = imgSource.width;
        canvas.height = imgSource.height;
        ctx.drawImage(imgSource, 0, 0);

        const rect = img.getBoundingClientRect();
        const x = event.clientX - rect.left;
        const y = event.clientY - rect.top;

        const scaleX = imgSource.width / img.width;
        const scaleY = imgSource.height / img.height;

        const imageData = ctx.getImageData(x * scaleX, y * scaleY, 1, 1);
        const [r, g, b] = imageData.data;
        
        const furtherScaleR = r > 0 ? 255 / r : 1.0;
        const furtherScaleG = g > 0 ? 255 / g : 1.0;
        const furtherScaleB = b > 0 ? 255 / b : 1.0;

        this.imageFilters.wb = {
          r: this.imageFilters.wb.r * furtherScaleR,
          g: this.imageFilters.wb.g * furtherScaleG,
          b: this.imageFilters.wb.b * furtherScaleB
        };
        
        this.isWhiteBalancePickerActive = false;
        this.applyImagePipeline();
      };
      imgSource.src = this.transformedImageUrl || this.imageUrl;
    },
    rotateLeft() { this.imageFilters.rotation = (this.imageFilters.rotation - 90 + 360) % 360; this.applyImagePipeline(); },
    rotateRight() { this.imageFilters.rotation = (this.imageFilters.rotation + 90) % 360; this.applyImagePipeline(); },
    flipHorizontal() { this.imageFilters.flippedH = !this.imageFilters.flippedH; this.applyImagePipeline(); },
    flipVertical() { this.imageFilters.flippedV = !this.imageFilters.flippedV; this.applyImagePipeline(); },
    resetFilters() {
      this.imageFilters = { rotation: 0, flippedH: false, flippedV: false, wb: { r: 1.0, g: 1.0, b: 1.0 } };
      this.transformedImageUrl = null; this.applyImagePipeline();
    },
    activateEyedropper() { 
      if (!this.selectedRecipe) {
        alert("Please select a grid square first to set its color via eyedropper.");
        return;
      }
      this.isEyedropperActive = true; 
    },
    pickColorWithEyedropper(event) {
      if (!this.isEyedropperActive) return;

      const img = this.$refs.grid?.$refs.calibrationImage;
      if (!img) return;

      const canvas = document.createElement('canvas');
      const ctx = canvas.getContext('2d');
      const imgSource = new Image();

      imgSource.onload = () => {
        canvas.width = imgSource.width;
        canvas.height = imgSource.height;
        ctx.drawImage(imgSource, 0, 0);

        const rect = img.getBoundingClientRect();
        const x = event.clientX - rect.left;
        const y = event.clientY - rect.top;

        const scaleX = imgSource.width / img.width;
        const scaleY = imgSource.height / img.height;

        const imageData = ctx.getImageData(x * scaleX, y * scaleY, 1, 1);
        const [r, g, b] = imageData.data;

        const recipeKey = JSON.stringify(this.selectedRecipe);
        this.colors[recipeKey] = [r, g, b];
        this.isEyedropperActive = false;
      };
      imgSource.src = this.transformedImageUrl || this.imageUrl;
    }
  }
};
</script>

<style scoped>
.container {
  padding: 24px;
  color: #e0e0e0;
  max-height: 100vh;
  overflow-y: auto;
}

.dark-theme {
  background: #1a1a1a;
}

h1 { margin-bottom: 8px; color: #fff; }
.subtitle { color: #888; margin-bottom: 32px; }

.section {
  background: #252525;
  padding: 20px;
  border-radius: 12px;
  margin-bottom: 24px;
}

.filament-grid {
  display: flex;
  gap: 16px;
  flex-wrap: wrap;
  margin-top: 16px;
}

.instructions.highlight {
  border-left: 4px solid #3498db;
  background: #1e2a35;
}

.instruction-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
  gap: 20px;
  margin-top: 12px;
}

.instruction-item {
  display: flex;
  gap: 12px;
  font-size: 14px;
  line-height: 1.4;
}

.instruction-item strong {
  display: block;
  color: #fff;
  margin-bottom: 4px;
}

.instruction-item p {
  margin: 0;
  color: #ccc;
}

.instruction-item .icon {
  font-size: 20px;
}

.instruction-item.special {
  background: rgba(52, 152, 219, 0.1);
  padding: 8px;
  border-radius: 6px;
}

.filament-card {
  background: #333;
  padding: 16px;
  border-radius: 8px;
  width: 240px;
}

.card-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 12px;
}

.filament-index {
  background: #444;
  padding: 2px 8px;
  border-radius: 4px;
  font-size: 12px;
  font-weight: bold;
}

.flat-input {
  background: transparent;
  border: none;
  border-bottom: 1px solid #555;
  color: #fff;
  padding: 4px;
  width: 120px;
}

.btn-icon { background: none; border: none; color: #888; cursor: pointer; font-size: 20px; }

.field { display: flex; justify-content: space-between; align-items: center; margin-top: 8px; }
.num-input { width: 60px; background: #444; border: 1px solid #555; color: #fff; border-radius: 4px; padding: 4px; }
.color-swatch { width: 40px; height: 30px; border: none; background: none; cursor: pointer; }

.add-btn {
  border: 2px dashed #444;
  background: none;
  color: #888;
  border-radius: 8px;
  width: 240px;
  cursor: pointer;
  transition: all 0.2s;
}

.add-btn:hover { border-color: #666; color: #aaa; }

.main-content { display: flex; gap: 24px; margin-top: 24px; }
.image-section { flex: 1; }
.sidebar { width: 320px; }

.toolbar-and-filters {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 16px;
}

.white-balance-controls { display: flex; gap: 8px; }

.btn {
  padding: 8px 16px;
  border-radius: 6px;
  border: none;
  cursor: pointer;
  font-weight: 500;
  transition: background 0.2s;
}

.btn-primary { background: #3b82f6; color: #fff; }
.btn-secondary { background: #4b5563; color: #fff; }
.btn-success { background: #10b981; color: #fff; }
.btn-success:disabled { background: #1f2937; color: #6b7280; cursor: not-allowed; }

.full-width { width: 100%; }

.stats { font-size: 18px; margin: 12px 0; color: #3b82f6; font-weight: bold; }
.actions { display: flex; gap: 8px; }

.recipe-display {
  background: #1a1a1a;
  padding: 12px;
  border-radius: 6px;
  font-family: monospace;
  font-size: 13px;
}

.hint { color: #666; font-style: italic; }

.checkbox-label {
  display: flex;
  align-items: center;
  gap: 10px;
  cursor: pointer;
  color: #e0e0e0;
  font-size: 14px;
}

.checkbox-label input {
  width: 18px;
  height: 18px;
  cursor: pointer;
}
</style>
