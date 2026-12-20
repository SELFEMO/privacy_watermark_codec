<script setup lang="ts">
import { computed } from "vue";
import { translator, type Language } from "../messages";
import type { FfmpegBinaryInfo, FfmpegRuntimeInfo, ReleaseMetadata } from "../types";

const props = defineProps<{
  language: Language;
  ffmpegInfo: FfmpegRuntimeInfo | null;
  ffmpegLoading: boolean;
  ffmpegError: string;
  releaseInfo: ReleaseMetadata | null;
}>();
const emit = defineEmits<{ refresh: [] }>();
const t = computed(() => translator(props.language));
const ffmpegBinaries = computed<FfmpegBinaryInfo[]>(() => {
  if (!props.ffmpegInfo) return [];
  return [props.ffmpegInfo.ffmpeg, props.ffmpegInfo.ffprobe, ...props.ffmpegInfo.extraBinaries].filter(
    (item): item is FfmpegBinaryInfo => Boolean(item),
  );
});

const ffmpegStatus = computed(() => {
  if (props.ffmpegLoading) {
    return { label: t.value("refreshing"), className: "idle", detail: "" };
  }
  if (props.ffmpegError) {
    return { label: t.value("resourceError"), className: "danger", detail: t.value("resourceErrorDetail") };
  }
  if (!props.ffmpegInfo) {
    return { label: t.value("waitingCheck"), className: "idle", detail: t.value("waitingCheckDetail") };
  }
  const { ffmpeg, ffprobe } = props.ffmpegInfo;
  if (!ffmpeg || !ffprobe) {
    return { label: t.value("missingBinary"), className: "danger", detail: t.value("missingBinaryDetail") };
  }
  if (ffmpeg.error || !ffmpeg.hashOk || ffprobe.error || !ffprobe.hashOk) {
    return { label: t.value("needsFix"), className: "warning", detail: t.value("needsFixDetail") };
  }

  // 只有执行用的 ffmpeg/ffprobe 都通过校验时才展示为可用，避免 ffplay 等非关键文件影响视频处理状态判断。
  // The runtime is marked usable only when executable ffmpeg/ffprobe pass verification, so optional ffplay does not block video processing status.
  return { label: t.value("runtimeOk"), className: "ok", detail: t.value("runtimeOkDetail") };
});
</script>

<template>
  <section class="panel panel-grid ffmpeg-grid">
    <article class="card runtime-card">
      <div class="section-heading"><span>FF</span><div><h2>{{ t("runtimeStatus") }}</h2><p>{{ t("runtimeStatusDesc") }}</p></div></div>
      <div class="card-body">
        <div :class="['runtime-overview', ffmpegStatus.className]">
          <div><strong>{{ ffmpegStatus.label }}</strong><span>{{ ffmpegStatus.detail }}</span></div>
          <button class="secondary-button" type="button" :disabled="ffmpegLoading" @click="emit('refresh')">{{ t("refresh") }}</button>
        </div>
        <div v-if="ffmpegInfo" class="ffmpeg-meta status-grid">
          <p><strong>{{ t("platform") }}</strong><span>{{ ffmpegInfo.platform }}</span></p>
          <p><strong>{{ t("ffmpegBuild") }}</strong><span>{{ ffmpegInfo.version }}</span></p>
          <p><strong>{{ t("utcCompileDate") }}</strong><span>{{ ffmpegInfo.utcCompileDate || t("undeclared") }}</span></p>
          <p><strong>{{ t("licenseJudgement") }}</strong><span>{{ ffmpegInfo.buildLicense }}</span></p>
          <p><strong>{{ t("sourceDesc") }}</strong><span>{{ ffmpegInfo.source }}</span></p>
        </div>
        <div v-if="releaseInfo" class="ffmpeg-meta status-grid">
          <p><strong>{{ t("autoUpdate") }}</strong><span>{{ releaseInfo.automaticUpdate ? t("enabled") : t("disabled") }}</span></p>
          <p><strong>{{ t("updateManifest") }}</strong><span>{{ releaseInfo.manifestUrl || t("notGenerated") }}</span></p>
          <p><strong>{{ t("packageSignature") }}</strong><span>{{ releaseInfo.packageSigning.signature || t("notGenerated") }}</span></p>
        </div>
        <div v-if="ffmpegError" class="status-card error"><strong>{{ t("ffmpegResourceFailed") }}</strong><p>{{ ffmpegError }}</p></div>
      </div>
    </article>
    <article class="card result-panel">
      <div class="section-heading"><span>SHA</span><div><h2>{{ t("binaryHash") }}</h2><p>{{ t("binaryHashDesc") }}</p></div></div>
      <div class="card-body">
        <div v-if="ffmpegBinaries.length" class="binary-list">
          <article v-for="binary in ffmpegBinaries" :key="binary.name" class="binary-card">
            <div class="decode-title">
              <strong>{{ binary.name }}</strong>
              <span :class="['scan-status', binary.hashOk ? 'not_detected' : 'detected']">{{ binary.hashOk ? t("hashOk") : t("hashNeedsFix") }}</span>
            </div>
            <p class="mono">{{ binary.versionLine || t("versionLineMissing") }}</p>
            <small>{{ t("path") }}: {{ binary.path }}</small>
            <small>{{ t("expectedSha") }}: {{ binary.expectedSha256 || t("notGenerated") }}</small>
            <small>{{ t("actualSha") }}: {{ binary.actualSha256 || t("notRead") }}</small>
            <small v-if="binary.error" class="error-text binary-error">{{ binary.error }}</small>
          </article>
        </div>
        <p v-else class="empty-state">{{ t("noCurrentBinary") }}</p>
      </div>
    </article>
    <article class="card result-panel">
      <div class="section-heading"><span>LIC</span><div><h2>{{ t("licenseBuild") }}</h2><p>{{ t("licenseBuildDesc") }}</p></div></div>
      <div class="card-body">
        <div v-if="ffmpegInfo" class="license-box">
          <h3>{{ t("buildParams") }}</h3><p class="mono">{{ ffmpegInfo.buildConfigure }}</p>
          <h3>{{ t("licenseOutput") }}</h3><pre>{{ ffmpegInfo.licenseText }}</pre>
        </div>
        <p v-else class="empty-state">{{ t("waitingFfmpeg") }}</p>
      </div>
    </article>
  </section>
</template>
