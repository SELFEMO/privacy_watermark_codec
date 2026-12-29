<script setup lang="ts">
import { computed } from "vue";
import { pickerHint, translator, type Language } from "../messages";
import { localizeRuntimeMessage } from "../progressDisplay";
import { basename, isVideoPath, RESULT_PAGE_SIZE, unicodeScalarCount, type EncodeResult } from "../taskState";
import type { DropTarget, EncodeItemResult, MediaForms } from "../types";
import ImportedFiles from "./ImportedFiles.vue";
import ResultPager from "./ResultPager.vue";

const props = defineProps<{
  language: Language;
  form: MediaForms["encode"];
  activeDropTarget: DropTarget | null;
  inputLocked: boolean;
  running: boolean;
  canEncode: boolean;
  result: EncodeResult | null;
}>();
const page = defineModel<number>("page", { required: true });
const writeKeyFile = defineModel<boolean>("writeKeyFile", { required: true });
const emit = defineEmits<{
  chooseInputs: [];
  chooseOutput: [];
  run: [];
  openOutput: [outputRoot: string];
}>();

const t = computed(() => translator(props.language));
const hasVideo = computed(() => props.form.inputPaths.some(isVideoPath));
const hasErrors = computed(() => Boolean(props.result?.manifestError || props.result?.failedCount));
const visibleItems = computed(() => {
  const start = (page.value - 1) * RESULT_PAGE_SIZE;
  return props.result?.items.slice(start, start + RESULT_PAGE_SIZE) ?? [];
});

function updateWatermarkText(event: Event) {
  const input = event.target as HTMLTextAreaElement;
  if ((event as InputEvent).isComposing) return;
  // 同步输入框和模型，避免超限输入在模型未变化时留在 DOM 中。
  // Synchronize the input and model even when truncation leaves the model unchanged.
  const value = Array.from(input.value).slice(0, 800).join("");
  input.value = value;
  props.form.text = value;
}

// 图片显示整图 PSNR。视频显示帧数，若有实测值则标出最差帧序号和 PSNR。
// Show whole-image PSNR for a photo. For video, show the frame count and the worst frame number and PSNR when available.
function encodeItemStatus(item: EncodeItemResult): string {
  if (item.succeeded === false) {
    if (!item.error) return t.value("progressFailed");
    return localizeRuntimeMessage(props.language, item.error) || item.error;
  }
  if (item.mediaType === "image") {
    return `PSNR ${item.psnr?.toFixed(2) ?? "-"} dB`;
  }
  const frames = t.value("frameCount", { count: item.frameCount ?? 0 });
  return item.worstFramePsnrDb != null
    ? `${frames} · ${t.value("worstFrame")} #${item.worstFrameIndex}: PSNR ${item.worstFramePsnrDb.toFixed(2)} dB`
    : frames;
}
</script>

<template>
  <section class="panel panel-grid encode-grid">
    <article class="card">
      <div class="section-heading"><span>01</span><div><h2>{{ t("mediaOutput") }}</h2><p>{{ t("mediaOutputDesc") }}</p></div></div>
      <div class="card-body">
        <button :class="['file-picker', { 'drag-active': activeDropTarget === 'encode-inputs' }]" type="button" data-drop-target="encode-inputs" :disabled="inputLocked" @click="emit('chooseInputs')"><strong>{{ t("chooseMedia") }}</strong><span>{{ activeDropTarget === "encode-inputs" ? t("dropRelease") : pickerHint(t, form.inputPaths, "chooseMediaHint") }}</span></button>
        <ImportedFiles v-model:paths="form.inputPaths" :disabled="inputLocked" :title="t('currentImport')" :clear-label="t('clearImportedFiles')" :remove-label="t('removeFile')" :previous-label="t('previousPage')" :next-label="t('nextPage')" />
        <button :class="['file-picker', { 'drag-active': activeDropTarget === 'output-directory' }]" type="button" data-drop-target="output-directory" :disabled="inputLocked" @click="emit('chooseOutput')"><strong>{{ t("chooseOutput") }}</strong><span>{{ activeDropTarget === "output-directory" ? t("dropRelease") : (form.outputDir || t("chooseOutputHint")) }}</span></button>
      </div>
    </article>

    <article class="card main-card">
      <div class="section-heading"><span>02</span><div><h2>{{ t("contentKey") }}</h2><p>{{ t("contentKeyDesc") }}</p></div></div>
      <div class="card-body">
        <label class="field"><span>{{ t("watermarkText") }}</span><textarea :value="form.text" :disabled="running" :placeholder="t('watermarkPlaceholder')" @input="updateWatermarkText" @compositionend="updateWatermarkText"></textarea><small>{{ unicodeScalarCount(form.text) }}/800</small></label>
        <div class="key-cards">
          <label :class="['key-card', { selected: form.keyMode === 'independent' }]"><input v-model="form.keyMode" :disabled="running" type="radio" value="independent" /><strong>{{ t("modeA") }}</strong><span>{{ t("modeADesc") }}</span></label>
          <label :class="['key-card', { selected: form.keyMode === 'shared' }]"><input v-model="form.keyMode" :disabled="running" type="radio" value="shared" /><strong>{{ t("modeB") }}</strong><span>{{ t("modeBDesc") }}</span></label>
          <label :class="['key-card', { selected: form.keyMode === 'custom' }]"><input v-model="form.keyMode" :disabled="running" type="radio" value="custom" /><strong>{{ t("modeC") }}</strong><span>{{ t("modeCDesc") }}</span></label>
        </div>
      </div>
    </article>

    <article class="card action-card">
      <div class="section-heading"><span>03</span><div><h2>{{ t("paramsRun") }}</h2><p>{{ t("paramsRunDesc") }}</p></div></div>
      <div class="card-body">
        <label v-if="form.keyMode === 'custom'" class="field"><span>{{ t("customPassword") }}</span><input v-model="form.customPassword" :disabled="running" type="password" autocomplete="new-password" :placeholder="t('customPasswordHint')" /></label>
        <details class="advanced-settings disclosure">
          <summary>
            <svg class="settings-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><path d="M2 5h11m4 0h5M2 12h4m4 0h12M2 19h9m4 0h7"/><circle cx="15" cy="5" r="2"/><circle cx="8" cy="12" r="2"/><circle cx="13" cy="19" r="2"/></svg>
            <span class="disclosure-label">{{ t("advancedOptions") }}</span>
            <span class="disclosure-value">{{ t("strengthSummary") }} <b>{{ form.strength }}</b><template v-if="hasVideo"> · <b>{{ form.frameParallelism }}×</b></template></span>
          </summary>
          <div class="advanced-body">
            <div class="field range-field">
              <span><label for="embed-strength">{{ t("embedStrength") }}</label><output for="embed-strength">{{ form.strength }}</output></span>
              <input id="embed-strength" v-model.number="form.strength" :disabled="running" type="range" min="3" max="20" step="1" />
              <small>{{ t("strengthHint") }}</small>
            </div>
            <div v-if="hasVideo" class="field range-field">
              <span><label for="encode-parallelism">{{ t("frameParallelism") }}</label><output for="encode-parallelism">{{ form.frameParallelism }}</output></span>
              <input id="encode-parallelism" v-model.number="form.frameParallelism" :disabled="running" type="range" min="1" max="8" step="1" />
              <small>{{ t("frameParallelismHint") }}</small>
            </div>
          </div>
        </details>
        <label class="toggle-row"><input v-model="writeKeyFile" type="checkbox" :disabled="form.keyMode !== 'custom' || running" /><span><strong>{{ t("writeKey") }}</strong><small>{{ form.keyMode === "custom" ? t("writeKeyCustom") : t("writeKeyRandom") }}</small></span></label>
        <small v-if="writeKeyFile" class="field-warning key-warning"><svg class="warning-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" aria-hidden="true"><path d="M12 2Q8 5 3 5v6q0 6 9 11 9-5 9-11V5q-5 0-9-3Z"/><path d="m12 8 3 3-3 3-3-3Z" fill="currentColor" stroke="none"/></svg>{{ t("keyFileWarning") }}</small>
        <div class="task-actions">
          <button class="primary" :disabled="!canEncode || inputLocked" @click="emit('run')">{{ running ? t("encoding") : t("startEncode") }}</button>
        </div>
        <div v-if="result" :class="['result-card', result.cancelled || hasErrors ? '' : 'success']">
          <h3>{{ result.cancelled ? t("progressCancelled") : hasErrors ? t("progressCompletedWithErrors") : t("encodeDone") }}</h3>
          <template v-if="result.hasOutput">
            <p>{{ t("output") }}: {{ result.outputRoot }}</p>
            <button class="secondary-button" type="button" @click="emit('openOutput', result.outputRoot)">{{ t("openOutput") }}</button>
          </template>
          <p v-else>{{ t("noMediaOutput") }}</p>
          <p v-if="result.manifestPath">{{ t("evidenceManifest") }}: {{ result.manifestPath }}</p>
          <p v-if="result.manifestError" class="field-warning">{{ t("manifestWriteFailed", { error: result.manifestError }) }}</p>
          <p v-if="result.hasKey" class="field-warning key-warning"><svg class="warning-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" aria-hidden="true"><path d="M12 2Q8 5 3 5v6q0 6 9 11 9-5 9-11V5q-5 0-9-3Z"/><path d="m12 8 3 3-3 3-3-3Z" fill="currentColor" stroke="none"/></svg>{{ t("keyFileWarning") }}</p>
          <ResultPager v-model:page="page" :total="result.items.length" :page-size="RESULT_PAGE_SIZE" :previous-label="t('previousPage')" :next-label="t('nextPage')" :label="t('resultPages')" />
          <div class="result-items">
            <article v-for="item in visibleItems" :key="item.outputPath || item.inputPath">
              <strong>{{ basename(item.outputPath || item.inputPath) }}</strong>
              <span>{{ encodeItemStatus(item) }}</span>
              <small class="path-line">{{ item.outputPath || item.inputPath }}</small>
            </article>
          </div>
        </div>
      </div>
    </article>
  </section>
</template>
