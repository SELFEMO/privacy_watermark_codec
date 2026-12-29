<script setup lang="ts">
import { computed } from "vue";
import { pickerHint, translator, type Language, type MessageKey } from "../messages";
import { basename, decodePartiallyRecovered, isVideoPath, RESULT_PAGE_SIZE, unicodeScalarCount, type DecodeResult } from "../taskState";
import type { DecodeItemResult, DropTarget, MediaForms, TimelineAnomalyRange } from "../types";
import ImportedFiles from "./ImportedFiles.vue";
import ResultPager from "./ResultPager.vue";

const props = defineProps<{
  language: Language;
  form: MediaForms["decode"];
  activeDropTarget: DropTarget | null;
  inputLocked: boolean;
  running: boolean;
  canDecode: boolean;
  hasDecodeCredentials: boolean;
  result: DecodeResult | null;
}>();
const page = defineModel<number>("page", { required: true });
const emit = defineEmits<{
  chooseInputs: [];
  chooseKey: [];
  run: [];
  retry: [index: number];
}>();

const t = computed(() => translator(props.language));
const hasVideo = computed(() => props.form.inputPaths.some(isVideoPath));
const visibleItems = computed(() => {
  const start = (page.value - 1) * RESULT_PAGE_SIZE;
  // 分页只展开当前页，流式事件即使乱序到达也不会把空槽或上千条详情送进渲染树。
  // Pagination expands only the current page, keeping empty slots and thousands of details out of the render tree even when streaming events arrive out of order.
  return props.result?.items.slice(start, start + RESULT_PAGE_SIZE).flatMap(
    (item, offset) => item ? [{ item, index: start + offset }] : [],
  ) ?? [];
});
const decodeSummary = computed(() => {
  if (!props.result) return "";
  const { completed, succeeded, partial } = props.result;
  return t.value("resultsSummary", { count: completed, succeeded, partial, failed: completed - succeeded - partial });
});

function integrityLabel(status: string): string {
  if (status === "intact") return t.value("noObviousTamper");
  if (status === "uncertain") return t.value("suspiciousChange");
  return t.value("modified");
}

const timelineLabels: Record<TimelineAnomalyRange["kind"], MessageKey> = {
  insertion: "timelineInsertion",
  deletion: "timelineDeletion",
  replacement: "timelineReplacement",
  duplicate: "timelineDuplicate",
  out_of_order: "timelineOutOfOrder",
};

function timelineFrameRange(start: number | null, end: number | null): string {
  if (start == null) return "-";
  return end != null && end !== start ? `${start}-${end}` : String(start);
}

// 摘要只展开前八段并标出余量，避免长视频的异常区间撑满结果卡。
// Show the first eight ranges and a count of the rest so long timelines fit the result card.
function timelineAnomalySummary(ranges: TimelineAnomalyRange[]): string {
  const visible = ranges.slice(0, 8).map((range) => {
    const kind = t.value(timelineLabels[range.kind]);
    const actual = range.physicalStartFrame != null
      ? `${t.value("timelineActual")} ${timelineFrameRange(range.physicalStartFrame, range.physicalEndFrame)}`
      : "";
    const expected = range.expectedStartFrame != null
      ? `${t.value("timelineExpected")} ${timelineFrameRange(range.expectedStartFrame, range.expectedEndFrame)}`
      : "";
    return `${kind} ${[actual, expected].filter(Boolean).join(" / ")}`.trim();
  });
  if (ranges.length > visible.length) {
    visible.push(t.value("timelineMore", { count: ranges.length - visible.length }));
  }
  return visible.join(" · ");
}

function decodeErrorLabel(item: DecodeItemResult): string {
  if (item.errorCode === "image_too_large" && item.imagePixels) return t.value("imageTooLarge", item.imagePixels);
  if (item.errorCode === "recovery_timeout") return t.value("recoveryTimedOut");
  if (item.errorCode === "header_not_found") return t.value("recoveryNotFound");
  if (item.errorCode === "payload_corrupted") return t.value("recoveryPayloadCorrupted");
  if (item.errorCode === "invalid_input") return t.value("recoveryInvalidInput");
  if (item.errorCode === "authentication_failed") return t.value("recoveryKeyMismatch");
  return t.value("recoveryOtherError");
}
</script>

<template>
  <section class="panel panel-grid decode-grid">
    <article class="card">
      <div class="section-heading"><span>01</span><div><h2>{{ t("selectDecodeMedia") }}</h2><p>{{ t("selectDecodeMediaDesc") }}</p></div></div>
      <div class="card-body">
        <button :class="['file-picker tall', { 'drag-active': activeDropTarget === 'decode-inputs' }]" type="button" data-drop-target="decode-inputs" :disabled="inputLocked" @click="emit('chooseInputs')"><strong>{{ t("chooseWatermarked") }}</strong><span>{{ activeDropTarget === "decode-inputs" ? t("dropRelease") : pickerHint(t, form.inputPaths, "chooseMediaClick") }}</span></button>
        <ImportedFiles v-model:paths="form.inputPaths" :disabled="inputLocked" :title="t('currentImport')" :clear-label="t('clearImportedFiles')" :remove-label="t('removeFile')" :previous-label="t('previousPage')" :next-label="t('nextPage')" />
      </div>
    </article>
    <article class="card action-card">
      <div class="section-heading"><span>02</span><div><h2>{{ t("credentials") }}</h2><p>{{ t("credentialsDesc") }}</p></div></div>
      <div class="card-body">
        <div class="credential-picker">
          <button :class="['file-picker', { 'drag-active': activeDropTarget === 'key-file' }]" type="button" data-drop-target="key-file" :disabled="inputLocked" @click="emit('chooseKey')">
            <strong>{{ t("chooseKeyFile") }}</strong>
            <span>{{ activeDropTarget === "key-file" ? t("dropRelease") : pickerHint(t, form.keyFiles, "chooseKeyFileHint") }}</span>
          </button>
          <ImportedFiles v-model:paths="form.keyFiles" :disabled="inputLocked" :title="t('currentImport')" :clear-label="t('clearKeyFile')" :remove-label="t('removeFile')" :previous-label="t('previousPage')" :next-label="t('nextPage')" />
        </div>
        <label class="field"><span>{{ t("orPassword") }}</span><input v-model="form.customPassword" :disabled="running" type="password" autocomplete="off" spellcheck="false" :placeholder="t('passwordModeC')" /><small v-if="form.customPassword && unicodeScalarCount(form.customPassword) < 12" class="field-warning">{{ t("customPasswordHint") }}</small></label>
        <details v-if="hasVideo" class="advanced-settings disclosure">
          <summary>
            <svg class="settings-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><path d="M2 5h11m4 0h5M2 12h4m4 0h12M2 19h9m4 0h7"/><circle cx="15" cy="5" r="2"/><circle cx="8" cy="12" r="2"/><circle cx="13" cy="19" r="2"/></svg>
            <span class="disclosure-label">{{ t("advancedOptions") }}</span>
            <span class="disclosure-value">{{ t("parallelismSummary") }} <b>{{ form.frameParallelism }}×</b></span>
          </summary>
          <div class="advanced-body">
            <div class="field range-field">
              <span><label for="decode-parallelism">{{ t("decodeFrameParallelism") }}</label><output for="decode-parallelism">{{ form.frameParallelism }}</output></span>
              <input id="decode-parallelism" v-model.number="form.frameParallelism" :disabled="running" type="range" min="1" max="8" step="1" />
              <small>{{ t("decodeFrameParallelismHint") }}</small>
            </div>
          </div>
        </details>
        <div class="task-actions"><button class="primary" :disabled="!canDecode || inputLocked" @click="emit('run')">{{ running ? t("decoding") : t("startDecode") }}</button></div>
      </div>
    </article>
    <article class="card result-panel">
      <div class="section-heading"><span>03</span><div><h2>{{ t("detectResult") }}</h2><p>{{ t("detectResultDesc") }}</p></div></div>
      <div class="card-body">
        <div v-if="result" class="result-card success decode-results">
          <p class="result-count">{{ decodeSummary }}</p>
          <ResultPager v-model:page="page" :total="result.items.length" :page-size="RESULT_PAGE_SIZE" :previous-label="t('previousPage')" :next-label="t('nextPage')" :label="t('resultPages')" />
          <article v-for="{ item, index } in visibleItems" :key="`${item.inputPath}-${index}`" :class="['decode-item', { failed: !item.succeeded }]">
            <div class="decode-title"><strong>{{ index + 1 }}. {{ basename(item.inputPath) }}</strong><span v-if="item.succeeded" :class="['integrity', item.integrity]">{{ integrityLabel(item.integrity) }}<template v-if="decodePartiallyRecovered(item)"> · {{ t("partiallyRecovered") }}</template></span><span v-else class="integrity failed">{{ t("decodeFailed") }}</span></div>
            <small v-if="item.succeeded && item.recoveryTimedOut" class="field-warning">{{ t("videoRecoveryTimedOut") }}</small>
            <p v-if="item.text" class="watermark-output">{{ item.text }}</p>
            <template v-else><p class="decode-error">{{ decodeErrorLabel(item) }}</p><button v-if="item.errorCode === 'recovery_timeout' || item.errorCode === 'header_not_found' || item.errorCode === 'payload_corrupted'" class="secondary-button" type="button" :disabled="inputLocked || !hasDecodeCredentials" @click="emit('retry', index)">{{ t("deepRecovery") }}</button></template>
            <details class="result-details disclosure">
              <summary><span class="disclosure-label">{{ t("resultDetails") }}</span></summary>
              <small class="path-line">{{ item.inputPath }}</small>
              <p v-if="item.error">{{ item.error }}</p>
              <small v-if="item.succeeded && item.mediaType === 'image'">{{ t("fingerprintDistance") }} {{ item.fingerprintDistance ?? "-" }} · {{ t("correctedCodewords") }} {{ item.correctedCodewords }}</small>
              <small v-else-if="item.succeeded">{{ t("validFrames") }} {{ item.validFrames ?? 0 }}/{{ item.frameCount ?? 0 }} · {{ t("expectedFrames") }} {{ item.expectedFrameCount ?? "-" }} · {{ t("modifiedFrames") }} {{ item.modifiedFrames ?? 0 }} · {{ t("missingFrames") }} {{ item.missingFrames ?? 0 }} · {{ t("insertedFrames") }} {{ item.insertedFrames ?? 0 }} · {{ t("deletedFrames") }} {{ item.deletedFrames ?? 0 }} · {{ t("replacedFrames") }} {{ item.replacedFrames ?? 0 }} · {{ t("duplicateFrames") }} {{ item.duplicateFrames ?? 0 }} · {{ t("outOfOrderFrames") }} {{ item.outOfOrderFrames ?? 0 }} · {{ t("unreadableFrames") }} {{ item.unreadableFrames ?? 0 }} · {{ t("transformedFrames") }} {{ item.transformedFrames ?? 0 }}</small>
              <small v-if="item.mediaType === 'video' && item.uncertainFrames != null">{{ t("uncertainFrames") }}: {{ item.uncertainFrames }}</small>
              <small v-if="item.timelineAnomalies?.length" class="timeline-summary">{{ t("timelineAnomalies") }}: {{ timelineAnomalySummary(item.timelineAnomalies) }}</small>
              <small v-if="item.succeeded && item.syncRegistration">{{ t("syncRegistration") }} {{ item.syncRegistration.rotationDegrees.toFixed(2) }}° / ×{{ item.syncRegistration.scale.toFixed(3) }} / Δ{{ item.syncRegistration.translationX }},{{ item.syncRegistration.translationY }} / {{ item.syncRegistration.score.toFixed(2) }}</small>
              <small v-if="item.syncRegistration?.mirrored">{{ t("mirroredTransform") }}</small>
              <small v-if="item.syncRegistration?.shearX">{{ t("shearTransform") }} {{ (Math.atan(item.syncRegistration.shearX) * 180 / Math.PI).toFixed(2) }}°</small>
              <small v-if="item.succeeded && item.tamperRegions.length">{{ t("tamperRegions") }} {{ item.tamperRegions.length }}</small>
            </details>
          </article>
        </div>
        <p v-else class="empty-state">{{ t("waitingDecode") }}</p>
      </div>
    </article>
  </section>
</template>
