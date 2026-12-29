<script setup lang="ts">
import { computed } from "vue";
import { translator, type Language } from "../messages";
import { formatProgressMessage, unitKindLabel } from "../progressDisplay";
import { basename } from "../taskState";
import type { TaskDisplay } from "../useMediaTasks";

const props = defineProps<{
  display: TaskDisplay;
  language: Language;
  busy: boolean;
  cancelling: boolean;
}>();
const emit = defineEmits<{ cancel: [] }>();

const t = computed(() => translator(props.language));
const progress = computed(() => props.display.progress);
const message = computed(() => formatProgressMessage(props.language, progress.value));
const unitLabel = computed(() => unitKindLabel(t.value, progress.value?.unitKind));
</script>

<template>
  <section v-if="progress" class="global-task-bar" :aria-label="display.label">
    <div class="global-task-heading">
      <strong>{{ display.label }}</strong>
      <span>{{ t("taskElapsed", { seconds: display.elapsedSeconds }) }}</span>
      <button v-if="busy" type="button" class="secondary-button" :disabled="cancelling" @click="emit('cancel')">
        {{ cancelling ? t("cancellingTask") : t("cancelTask") }}
      </button>
    </div>
    <div class="progress-card" :class="progress.outcome">
      <div class="progress-top"><strong>{{ t("progressTitle") }}</strong><span>{{ display.percent }}%</span></div>
      <div class="progress-track" role="progressbar" :aria-label="t('progressTitle')" :aria-valuenow="display.percent" :aria-valuemin="0" :aria-valuemax="100">
        <div class="progress-fill" :style="{ transform: `scaleX(${display.percent / 100})` }"></div>
      </div>
      <p class="progress-phase" role="status">{{ display.status }}</p>
      <p class="progress-meta">
        <span v-if="progress.currentPath" :title="progress.currentPath">{{ basename(progress.currentPath) }}</span>
        <span v-if="progress.total">{{ t("progressFiles") }} {{ progress.current }}/{{ progress.total }}</span>
        <span v-if="progress.filesSucceeded != null">{{ t("progressSucceeded") }} {{ progress.filesSucceeded }}</span>
        <span v-if="progress.filesFailed != null">{{ t(progress.task === "decode" ? "progressNotFullySucceeded" : "progressFailedCount") }} {{ progress.filesFailed }}</span>
      </p>
      <details v-if="progress.unitTotal" class="progress-details disclosure">
        <summary><span class="disclosure-label">{{ message && message !== display.status ? message : unitLabel }}</span></summary>
        <small>{{ unitLabel }} {{ progress.unitCurrent }}/{{ progress.unitTotal }} {{ progress.unitLabel }}</small>
      </details>
      <p v-else-if="message && message !== display.status" class="progress-description">{{ message }}</p>
    </div>
  </section>
</template>
