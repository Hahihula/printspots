<template>
  <div class="completion-screen">
    <div class="content-wrapper">

      <!-- Title and Message -->
      <h1 class="title">3MF Generated Successfully!</h1>
      <p class="subtitle">Your printspot is ready to print</p>

      <!-- Success Icon -->
      <div class="success-icon">
        <svg xmlns="http://www.w3.org/2000/svg" class="checkmark" fill="none" viewBox="0 0 24 24" stroke="currentColor">
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7" />
        </svg>
      </div>

      <!-- Stats Grid -->
      <div class="stats-grid">
        <template v-if="projectType === 'label'">
          <div class="stat-card">
            <div class="stat-label">Total Geometry</div>
            <div class="stat-row">
              <span>Vertices:</span>
              <span class="stat-value">{{ meshStats.black_vertices.toLocaleString() }}</span>
            </div>
            <div class="stat-row">
              <span>Triangles:</span>
              <span class="stat-value">{{ meshStats.black_triangles.toLocaleString() }}</span>
            </div>
          </div>
          <div class="stat-card">
            <div class="stat-label">Color Objects</div>
            <div class="stat-row">
              <span>Count:</span>
              <span class="stat-value">{{ meshStats.white_vertices.toLocaleString() }}</span>
            </div>
          </div>
        </template>
        <template v-else>
          <div class="stat-card">
            <div class="stat-label">Black Mesh</div>
            <div class="stat-row">
              <span>Vertices:</span>
              <span class="stat-value">{{ meshStats.black_vertices.toLocaleString() }}</span>
            </div>
            <div class="stat-row">
              <span>Triangles:</span>
              <span class="stat-value">{{ meshStats.black_triangles.toLocaleString() }}</span>
            </div>
          </div>
          <div class="stat-card">
            <div class="stat-label">White Mesh</div>
            <div class="stat-row">
              <span>Vertices:</span>
              <span class="stat-value">{{ meshStats.white_vertices.toLocaleString() }}</span>
            </div>
            <div class="stat-row">
              <span>Triangles:</span>
              <span class="stat-value">{{ meshStats.white_triangles.toLocaleString() }}</span>
            </div>
          </div>
        </template>
      </div>

      <!-- File Path -->
      <div class="file-info">
        <div class="file-path-label">Saved to:</div>
        <div class="file-path">{{ meshStats.output_path }}</div>
      </div>

      <!-- Important Notice (not shown for labels) -->
      <div v-if="projectType !== 'label'" class="notice">
        <svg xmlns="http://www.w3.org/2000/svg" class="notice-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor">
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
            d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z" />
        </svg>
        <div>
          <div class="notice-title">Important Slicer Settings</div>
          <ul class="notice-list">
            <li>Layer Height: <strong>{{ layerThickness }}mm</strong></li>
            <li>Infill: <strong>100%</strong> for both meshes</li>
          </ul>
        </div>
      </div>

      <!-- Action Buttons -->
      <div class="actions">
        <button @click="openFolder" class="btn-secondary">
          <svg xmlns="http://www.w3.org/2000/svg" class="btn-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
              d="M3 7v10a2 2 0 002 2h14a2 2 0 002-2V9a2 2 0 00-2-2h-6l-2-2H5a2 2 0 00-2 2z" />
          </svg>
          Open Folder
        </button>
        <button @click="openPreview" :disabled="previewLoading" class="btn-preview">
          <svg v-if="!previewLoading" xmlns="http://www.w3.org/2000/svg" class="btn-icon" fill="none"
            viewBox="0 0 24 24" stroke="currentColor">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
              d="M14 10l-2 1m0 0l-2-1m2 1v2.5M20 7l-2 1m2-1l-2-1m2 1v2.5M14 4l-2-1-2 1M4 7l2-1M4 7l2 1M4 7v2.5M12 21l-2-1m2 1l2-1m-2 1v-2.5M6 18l-2-1v-2.5M18 18l2-1v-2.5" />
          </svg>
          <svg v-else class="animate-spin btn-icon" xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24">
            <circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4"></circle>
            <path class="opacity-75" fill="currentColor"
              d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z">
            </path>
          </svg>
          {{ previewLoading ? 'Loading...' : 'Preview 3D' }}
        </button>
        <button @click="startNewProject" class="btn-primary">
          <svg xmlns="http://www.w3.org/2000/svg" class="btn-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4" />
          </svg>
          New Project
        </button>
      </div>
    </div>

    <!-- ── 3D Preview Overlay ── -->
    <div v-if="showPreview" class="preview-overlay">
      <!-- Header -->
      <div class="preview-header">
        <span class="preview-title">3D Preview</span>
        <span class="preview-hint">Drag to rotate · Scroll to zoom · Right-drag to pan</span>
        <button @click="closePreview" class="preview-close" title="Close">
          <svg xmlns="http://www.w3.org/2000/svg" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" />
          </svg>
        </button>
      </div>

      <!-- Body: sidebar + viewer -->
      <div class="preview-body">

        <!-- Parts / Objects sidebar -->
        <div class="parts-panel">
          <div class="parts-header">
            <span class="parts-title">Objects</span>
            <div class="parts-actions" v-if="parts.length > 0">
              <button @click="setAllVisible(true)" class="parts-action-btn" title="Show all">
                <svg xmlns="http://www.w3.org/2000/svg" class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
                    d="M15 12a3 3 0 11-6 0 3 3 0 016 0z" />
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
                    d="M2.458 12C3.732 7.943 7.523 5 12 5c4.478 0 8.268 2.943 9.542 7-1.274 4.057-5.064 7-9.542 7-4.477 0-8.268-2.943-9.542-7z" />
                </svg>
                All
              </button>
              <button @click="setAllVisible(false)" class="parts-action-btn" title="Hide all">
                <svg xmlns="http://www.w3.org/2000/svg" class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
                    d="M13.875 18.825A10.05 10.05 0 0112 19c-4.478 0-8.268-2.943-9.543-7a9.97 9.97 0 011.563-3.029m5.858.908a3 3 0 114.243 4.243M9.878 9.878l4.242 4.242M9.88 9.88l-3.29-3.29m7.532 7.532l3.29 3.29M3 3l3.59 3.59m0 0A9.953 9.953 0 0112 5c4.478 0 8.268 2.943 9.543 7a10.025 10.025 0 01-4.132 5.411m0 0L21 21" />
                </svg>
                None
              </button>
            </div>
          </div>

          <!-- Loading state -->
          <div v-if="previewLoading" class="parts-loading">
            <svg class="animate-spin h-5 w-5 text-primary mb-2" xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24">
              <circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4"></circle>
              <path class="opacity-75" fill="currentColor"
                d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z">
              </path>
            </svg>
            <span>Loading…</span>
          </div>

          <!-- Parts list -->
          <div v-else-if="parts.length > 0" class="parts-list">
            <div v-for="(part, idx) in parts" :key="idx"
              class="part-row"
              :class="{ 'part-hidden': !part.visible }"
              @click="togglePart(idx)">
              <!-- Color swatch (shown when name is a hex color) -->
              <div class="part-swatch"
                :style="isHexColor(part.name) ? { background: part.name } : { background: 'rgba(255,255,255,0.15)' }">
              </div>
              <!-- Name -->
              <span class="part-name" :title="part.name">{{ part.name }}</span>
              <!-- Eye icon -->
              <button class="part-eye" @click.stop="togglePart(idx)" :title="part.visible ? 'Hide' : 'Show'">
                <!-- Eye open -->
                <svg v-if="part.visible" xmlns="http://www.w3.org/2000/svg" class="h-4 w-4" fill="none"
                  viewBox="0 0 24 24" stroke="currentColor">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
                    d="M15 12a3 3 0 11-6 0 3 3 0 016 0z" />
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
                    d="M2.458 12C3.732 7.943 7.523 5 12 5c4.478 0 8.268 2.943 9.542 7-1.274 4.057-5.064 7-9.542 7-4.477 0-8.268-2.943-9.542-7z" />
                </svg>
                <!-- Eye closed -->
                <svg v-else xmlns="http://www.w3.org/2000/svg" class="h-4 w-4" fill="none" viewBox="0 0 24 24"
                  stroke="currentColor">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2"
                    d="M13.875 18.825A10.05 10.05 0 0112 19c-4.478 0-8.268-2.943-9.543-7a9.97 9.97 0 011.563-3.029m5.858.908a3 3 0 114.243 4.243M9.878 9.878l4.242 4.242M9.88 9.88l-3.29-3.29m7.532 7.532l3.29 3.29M3 3l3.59 3.59m0 0A9.953 9.953 0 0112 5c4.478 0 8.268 2.943 9.543 7a10.025 10.025 0 01-4.132 5.411m0 0L21 21" />
                </svg>
              </button>
            </div>
          </div>

          <div v-else-if="!previewLoading && !previewError" class="parts-empty">
            No objects found
          </div>
        </div>

        <!-- Viewer area -->
        <div class="viewer-area">
          <div v-if="previewError" class="preview-error">
            <p>{{ previewError }}</p>
            <button @click="closePreview" class="btn-secondary" style="margin-top:1rem">Close</button>
          </div>
          <div ref="viewerContainer" class="viewer-container"></div>
        </div>

      </div>
    </div>
  </div>
</template>

<script setup>
import { ref, nextTick } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import * as OV from 'online-3d-viewer';

const props = defineProps({
  meshStats: { type: Object, required: true },
  layerThickness: { type: Number, required: true },
  projectType: { type: String, default: 'grayscale' }
});

const emit = defineEmits(['start-new-project']);

const showPreview = ref(false);
const previewLoading = ref(false);
const previewError = ref(null);
const viewerContainer = ref(null);
const parts = ref([]);

let embeddedViewer = null;

function isHexColor(name) {
  return /^#[0-9A-Fa-f]{6}$/.test(name);
}

async function openPreview() {
  showPreview.value = true;
  previewLoading.value = true;
  previewError.value = null;
  parts.value = [];

  await nextTick();

  try {
    const base64 = await invoke('read_file_as_base64', { path: props.meshStats.output_path });

    const binaryStr = atob(base64);
    const bytes = new Uint8Array(binaryStr.length);
    for (let i = 0; i < binaryStr.length; i++) bytes[i] = binaryStr.charCodeAt(i);
    const file = new File([bytes], 'output.3mf', { type: 'model/3mf' });

    embeddedViewer = new OV.EmbeddedViewer(viewerContainer.value, {
      backgroundColor: new OV.RGBAColor(22, 22, 26, 255),
      defaultColor: new OV.RGBColor(180, 180, 180),
      onModelLoaded: () => {
        previewLoading.value = false;
        buildPartsList();
      },
      onModelLoadFailed: () => {
        previewLoading.value = false;
        previewError.value = 'Failed to load the 3D model. The file may be corrupted.';
      }
    });

    embeddedViewer.LoadModelFromFileList([file]);
  } catch (err) {
    previewLoading.value = false;
    previewError.value = `Failed to load preview: ${err}`;
  }
}

function buildPartsList() {
  if (!embeddedViewer) return;
  const model = embeddedViewer.GetModel();
  if (!model) return;

  const list = [];
  for (let i = 0; i < model.MeshCount(); i++) {
    list.push({
      name: model.GetMesh(i).GetName(),
      index: i,
      visible: true,
    });
  }
  parts.value = list;
}

function applyVisibility() {
  if (!embeddedViewer) return;
  // Build a Set of visible mesh names for O(1) lookup in the hot callback
  const visibleNames = new Set(
    parts.value.filter(p => p.visible).map(p => p.name)
  );
  embeddedViewer.GetViewer().SetMeshesVisibility((userData) => {
    const name = userData.originalMeshInstance.mesh.GetName();
    return visibleNames.has(name);
  });
}

function togglePart(idx) {
  parts.value[idx].visible = !parts.value[idx].visible;
  applyVisibility();
}

function setAllVisible(visible) {
  parts.value.forEach(p => p.visible = visible);
  applyVisibility();
}

function closePreview() {
  showPreview.value = false;
  previewLoading.value = false;
  previewError.value = null;
  parts.value = [];
  if (embeddedViewer) {
    embeddedViewer.Destroy();
    embeddedViewer = null;
  }
  if (viewerContainer.value) {
    viewerContainer.value.innerHTML = '';
  }
}

async function openFolder() {
  try {
    await invoke('show_in_folder', { path: props.meshStats.output_path });
  } catch (e) {
    console.error('Failed to open folder:', e);
  }
}

function startNewProject() {
  emit('start-new-project');
}
</script>

<style scoped>
.completion-screen {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 100%;
  background: linear-gradient(135deg, rgba(0, 188, 212, 0.05) 0%, rgba(233, 30, 99, 0.05) 100%);
  padding: 2rem;
  overflow-y: auto;
}

.content-wrapper {
  max-width: 700px;
  width: 100%;
  text-align: center;
}

.success-icon {
  width: 80px;
  height: 80px;
  margin: 0 auto 2rem;
  background: linear-gradient(135deg, var(--primary), var(--secondary));
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  animation: scaleIn 0.5s ease-out;
}

.checkmark {
  width: 48px;
  height: 48px;
  color: white;
  stroke-width: 3;
}

@keyframes scaleIn {
  from { transform: scale(0); opacity: 0; }
  to   { transform: scale(1); opacity: 1; }
}

.title {
  font-size: 2rem;
  font-weight: 800;
  color: white;
  margin-bottom: 0.5rem;
}

.subtitle {
  font-size: 1.125rem;
  color: var(--text-muted);
  margin-bottom: 3rem;
}

.stats-grid {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 1rem;
  margin-bottom: 2rem;
}

.stat-card {
  background: rgba(255, 255, 255, 0.05);
  border: 1px solid rgba(255, 255, 255, 0.1);
  border-radius: 12px;
  padding: 1.5rem;
  transition: all 0.3s;
}

.stat-card:hover {
  background: rgba(255, 255, 255, 0.08);
  transform: translateY(-2px);
}

.stat-label {
  font-size: 0.875rem;
  color: var(--text-muted);
  text-transform: uppercase;
  letter-spacing: 0.05em;
  margin-bottom: 1rem;
  font-weight: 700;
  border-bottom: 2px solid rgba(255, 255, 255, 0.1);
  padding-bottom: 0.5rem;
}

.stat-row {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 0.875rem;
  color: var(--text);
  margin-bottom: 0.5rem;
}

.stat-row:last-child { margin-bottom: 0; }

.stat-value {
  font-weight: 700;
  color: var(--primary);
  font-family: 'Courier New', monospace;
}

.file-info {
  background: rgba(0, 0, 0, 0.2);
  border: 1px solid rgba(255, 255, 255, 0.1);
  border-radius: 8px;
  padding: 1rem;
  margin-bottom: 2rem;
}

.file-path-label {
  font-size: 0.75rem;
  color: var(--text-muted);
  margin-bottom: 0.5rem;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  font-weight: 600;
}

.file-path {
  font-family: 'Courier New', monospace;
  font-size: 0.875rem;
  color: var(--text);
  word-break: break-all;
}

.notice {
  background: rgba(255, 165, 0, 0.1);
  border: 1px solid rgba(255, 165, 0, 0.3);
  border-radius: 8px;
  padding: 1rem;
  margin-bottom: 2rem;
  display: flex;
  gap: 1rem;
  text-align: left;
}

.notice-icon { width: 24px; height: 24px; color: orange; flex-shrink: 0; }
.notice-title { font-weight: 700; color: orange; margin-bottom: 0.5rem; }
.notice-list { list-style: none; padding: 0; margin: 0; font-size: 0.875rem; color: var(--text); }
.notice-list li { margin-bottom: 0.25rem; }

.actions {
  display: flex;
  gap: 1rem;
  justify-content: center;
  flex-wrap: wrap;
}

.btn-primary,
.btn-secondary,
.btn-preview {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.875rem 1.75rem;
  border-radius: 8px;
  font-weight: 600;
  font-size: 1rem;
  cursor: pointer;
  transition: all 0.2s;
  border: none;
}

.btn-primary {
  background: linear-gradient(135deg, var(--primary), var(--secondary));
  color: white;
}

.btn-primary:hover { transform: translateY(-2px); box-shadow: 0 8px 24px rgba(0, 188, 212, 0.3); }

.btn-secondary {
  background: rgba(255, 255, 255, 0.05);
  border: 1px solid rgba(255, 255, 255, 0.1);
  color: white;
}

.btn-secondary:hover { background: rgba(255, 255, 255, 0.1); transform: translateY(-2px); }

.btn-preview {
  background: rgba(99, 102, 241, 0.15);
  border: 1px solid rgba(99, 102, 241, 0.4);
  color: #a5b4fc;
}

.btn-preview:hover:not(:disabled) { background: rgba(99, 102, 241, 0.3); transform: translateY(-2px); }
.btn-preview:disabled { opacity: 0.6; cursor: not-allowed; }

.btn-icon { width: 20px; height: 20px; }

/* ── Preview Overlay ── */

.preview-overlay {
  position: fixed;
  inset: 0;
  z-index: 2000;
  background: #16161a;
  display: flex;
  flex-direction: column;
}

.preview-header {
  height: 48px;
  background: rgba(255, 255, 255, 0.04);
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);
  display: flex;
  align-items: center;
  padding: 0 1.25rem;
  gap: 1rem;
  flex-shrink: 0;
}

.preview-title { font-weight: 700; font-size: 0.9rem; color: white; }

.preview-hint { font-size: 0.75rem; color: var(--text-muted); flex: 1; }

.preview-close {
  background: rgba(255, 255, 255, 0.06);
  border: 1px solid rgba(255, 255, 255, 0.1);
  border-radius: 6px;
  color: white;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0.3rem;
  transition: background 0.15s;
}

.preview-close:hover { background: rgba(255, 255, 255, 0.14); }

/* ── Body: sidebar + viewer ── */

.preview-body {
  flex: 1;
  display: flex;
  overflow: hidden;
}

/* ── Parts sidebar ── */

.parts-panel {
  width: 220px;
  flex-shrink: 0;
  background: rgba(0, 0, 0, 0.3);
  border-right: 1px solid rgba(255, 255, 255, 0.07);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.parts-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.6rem 0.85rem;
  border-bottom: 1px solid rgba(255, 255, 255, 0.07);
  flex-shrink: 0;
}

.parts-title {
  font-size: 0.7rem;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: var(--text-muted);
}

.parts-actions { display: flex; gap: 0.4rem; }

.parts-action-btn {
  display: flex;
  align-items: center;
  gap: 0.25rem;
  background: rgba(255, 255, 255, 0.06);
  border: 1px solid rgba(255, 255, 255, 0.1);
  border-radius: 4px;
  color: var(--text-muted);
  font-size: 0.65rem;
  padding: 0.2rem 0.4rem;
  cursor: pointer;
  transition: background 0.15s, color 0.15s;
}

.parts-action-btn:hover { background: rgba(255, 255, 255, 0.12); color: white; }

.parts-list {
  flex: 1;
  overflow-y: auto;
  padding: 0.4rem 0;
}

.part-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.4rem 0.85rem;
  cursor: pointer;
  transition: background 0.12s;
  user-select: none;
}

.part-row:hover { background: rgba(255, 255, 255, 0.05); }
.part-row.part-hidden { opacity: 0.4; }

.part-swatch {
  width: 12px;
  height: 12px;
  border-radius: 3px;
  border: 1px solid rgba(255, 255, 255, 0.15);
  flex-shrink: 0;
}

.part-name {
  flex: 1;
  font-size: 0.78rem;
  color: white;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.part-eye {
  background: transparent;
  border: none;
  color: var(--text-muted);
  cursor: pointer;
  padding: 0.15rem;
  display: flex;
  align-items: center;
  flex-shrink: 0;
  border-radius: 3px;
  transition: color 0.12s, background 0.12s;
}

.part-eye:hover { color: white; background: rgba(255, 255, 255, 0.1); }

.parts-loading,
.parts-empty {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  font-size: 0.78rem;
  gap: 0.4rem;
}

/* ── Viewer area ── */

.viewer-area {
  flex: 1;
  position: relative;
  overflow: hidden;
}

.viewer-container {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
}

.preview-error {
  position: absolute;
  inset: 0;
  z-index: 10;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  color: #f87171;
  text-align: center;
  padding: 2rem;
}
</style>
