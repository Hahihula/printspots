<template>
  <div class="color-calibration-view">
     <div class="header">
        <button @click="goBack" class="back-btn">← Back to Dashboard</button>
     </div>
     <ColorPaletteCalibration />
  </div>
</template>

<script setup>
import { useRouter } from 'vue-router';
import ColorPaletteCalibration from '../components/palette/ColorPaletteCalibration.vue';

const router = useRouter();

function goBack() {
  router.push('/');
}
</script>

<style scoped>
.color-calibration-view {
  min-height: 100vh;
  background-color: #1a1a1a;
  display: flex;
  flex-direction: column;
}

.header {
  padding: 16px 24px;
  background: #252525;
  border-bottom: 1px solid #333;
}

.back-btn {
  background: none;
  border: none;
  color: #3b82f6;
  cursor: pointer;
  font-size: 16px;
  font-weight: 500;
}

.back-btn:hover {
  text-decoration: underline;
}
</style>
