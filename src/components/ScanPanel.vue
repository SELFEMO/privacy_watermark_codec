<script setup lang="ts">
import { computed } from "vue";
import { pickerHint, translator, type Language } from "../messages";
import { basename, RESULT_PAGE_SIZE } from "../taskState";
import type { DropTarget, MediaForms, ScanDetection, ScanItemResult, ScanResponse } from "../types";
import ImportedFiles from "./ImportedFiles.vue";
import ResultPager from "./ResultPager.vue";

const props = defineProps<{
  language: Language;
  form: MediaForms["scan"];
  activeDropTarget: DropTarget | null;
  inputLocked: boolean;
  running: boolean;
  canScan: boolean;
  result: ScanResponse | null;
}>();
const page = defineModel<number>("page", { required: true });
const emit = defineEmits<{ chooseInputs: []; run: [] }>();

const t = computed(() => translator(props.language));
const visibleItems = computed(() => {
  const start = (page.value - 1) * RESULT_PAGE_SIZE;
  return props.result?.items.slice(start, start + RESULT_PAGE_SIZE) ?? [];
});

function scanSummary(item: ScanItemResult): string {
  const zh = props.language === "zh";
  if (item.error) {
    if (item.errorCode === "image_too_large" && item.imagePixels) return t.value("imageTooLarge", item.imagePixels);
    return zh ? item.error : t.value("scanFailed");
  }
  if (item.status === "detected") {
    return zh ? "发现公开水印头；内容尚未使用密钥验证。" : "Public watermark header found; content has not been authenticated with a key.";
  }
  return zh ? "未发现公开水印头；这不能证明不存在水印。" : "No public watermark header found; this does not prove the absence of a watermark.";
}

function detectionAccessLabel(detection: ScanDetection): string {
  if (detection.kind === "keyword_clue") return t.value("unverifiedClue");
  return detection.needsKey ? t.value("needKey") : t.value("readable");
}
</script>

<template>
  <section class="panel panel-grid scan-grid">
    <article class="card action-card">
      <div class="section-heading"><span>01</span><div><h2>{{ t("importUnknown") }}</h2><p>{{ t("importUnknownDesc") }}</p></div></div>
      <div class="card-body">
        <button :class="['file-picker tall', { 'drag-active': activeDropTarget === 'scan-inputs' }]" type="button" data-drop-target="scan-inputs" :disabled="inputLocked" @click="emit('chooseInputs')">
          <strong>{{ t("chooseUnknown") }}</strong>
          <span>{{ activeDropTarget === "scan-inputs" ? t("dropRelease") : pickerHint(t, form.inputPaths, "chooseMediaClick") }}</span>
        </button>
        <ImportedFiles v-model:paths="form.inputPaths" :disabled="inputLocked" :title="t('currentImport')" :clear-label="t('clearImportedFiles')" :remove-label="t('removeFile')" :previous-label="t('previousPage')" :next-label="t('nextPage')" />
        <div class="task-actions">
          <button class="primary" :disabled="!canScan || inputLocked" @click="emit('run')">{{ running ? t("scanning") : t("scanWatermark") }}</button>
        </div>
        <p class="hint-text">{{ t("scanHint") }}</p>
      </div>
    </article>
    <article class="card result-panel wide-result">
      <div class="section-heading"><span>02</span><div><h2>{{ t("scanFeedback") }}</h2><p>{{ t("scanFeedbackDesc") }}</p></div></div>
      <div class="card-body">
        <div v-if="result" class="scan-results">
          <p v-if="result.cancelled">{{ t("scanCancelled", { count: result.items.length }) }}</p>
          <ResultPager v-model:page="page" :total="result.items.length" :page-size="RESULT_PAGE_SIZE" :previous-label="t('previousPage')" :next-label="t('nextPage')" :label="t('detectResult')" />
          <article v-for="item in visibleItems" :key="item.inputPath" class="scan-item">
            <div class="decode-title">
              <strong>{{ basename(item.inputPath) }}</strong>
              <span :class="['scan-status', item.error ? 'failed' : item.status]">{{ item.error ? t("failure") : item.status === "detected" ? t("foundTrace") : t("notDetected") }}</span>
            </div>
            <p class="scan-summary">{{ scanSummary(item) }}</p>
            <small v-if="item.width && item.height">{{ t("imageSize") }} {{ item.width }}×{{ item.height }}</small>
            <div v-if="item.detections.length" class="detection-list">
              <article v-for="detection in item.detections" :key="`${detection.detector}-${detection.label}`">
                <div>
                  <strong>{{ detection.kind === 'public_header' ? (language === 'zh' ? '公开水印头' : 'Public watermark header') : (language === 'zh' ? '关键词线索' : 'Keyword clue') }}</strong>
                  <span>{{ detectionAccessLabel(detection) }}</span>
                </div>
                <p v-if="detection.header">{{ detection.header.algorithm }} · salt {{ detection.header.saltHex }} · {{ language === 'zh' ? '载荷字节' : 'Payload bytes' }} {{ detection.header.bodyLen }} · {{ language === 'zh' ? '步长' : 'Route step' }} {{ detection.header.routeStep }} · {{ language === 'zh' ? '强度' : 'Strength' }} {{ detection.header.strength }} · {{ detection.header.originalWidth ?? '–' }}×{{ detection.header.originalHeight ?? '–' }}</p>
                <p v-else>{{ language === 'en' && detection.label === 'Stable Diffusion 参数块' ? 'Stable Diffusion parameter block' : detection.label }}: {{ detection.content }}</p>
              </article>
            </div>
          </article>
        </div>
        <p v-else class="empty-state">{{ t("waitingScan") }}</p>
      </div>
    </article>
  </section>
</template>
