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
const distribution = computed(() => props.ffmpegInfo?.distribution);
const ffmpegBinaries = computed<FfmpegBinaryInfo[]>(() => {
  if (!props.ffmpegInfo) return [];
  return [props.ffmpegInfo.ffmpeg, props.ffmpegInfo.ffprobe].filter(
    (item): item is FfmpegBinaryInfo => Boolean(item),
  );
});

// 优先显示加载或资源错误，再区分尚未检查、缺少工具、校验或执行失败。两项工具均可用才显示正常。
// Show loading and resource errors first, then pending checks, missing tools and hash or execution failures. Both tools must pass for a ready status.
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
          <p><strong>{{ t("licenseJudgement") }}</strong><span>{{ distribution?.license || ffmpegInfo.buildLicense }}</span></p>
          <p v-if="!distribution"><strong>{{ t("sourceDesc") }}</strong><span>{{ ffmpegInfo.source }}</span></p>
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
            <small v-if="binary.originalSha256">{{ t("originalSha") }}: {{ binary.originalSha256 }}</small>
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
          <template v-if="distribution">
            <h3>{{ t("ffmpegSources") }}</h3>
            <div class="ffmpeg-meta">
              <p>
                <strong>{{ t(distribution.binarySourceVerified ? "providerVerified" : "providerPending") }}</strong>
                <span>{{ distribution.provider }}</span>
                <span class="source-url">{{ distribution.providerUrl }}</span>
              </p>
              <p><strong>{{ t("upstreamSource") }}</strong><span class="source-url">{{ distribution.upstreamSourceUrl }}</span></p>
              <p>
                <strong>{{ t("correspondingSource") }}</strong>
                <template v-if="ffmpegInfo.sourceBundle">
                  <span>{{ t("sourceBundleHint") }}</span>
                  <span class="source-url mono">{{ ffmpegInfo.sourceBundle.file }}</span>
                  <strong>SHA-256</strong>
                  <span class="source-url mono">{{ ffmpegInfo.sourceBundle.sha256 }}</span>
                </template>
                <span v-else-if="distribution.correspondingSourceUrl" class="source-url">{{ distribution.correspondingSourceUrl }}</span>
                <span v-else>{{ t("sourceUnavailable") }}</span>
              </p>
              <p v-if="distribution.pending.length">{{ t("distributionPending") }}</p>
            </div>
          </template>
          <h3>{{ t("buildParams") }}</h3><p class="mono">{{ ffmpegInfo.buildConfigure }}</p>
          <details v-if="ffmpegInfo.licenseText" class="disclosure result-details">
            <summary><span class="disclosure-label">{{ t("licenseOutput") }}</span></summary>
            <pre tabindex="0">{{ ffmpegInfo.licenseText }}</pre>
          </details>
        </div>
        <p v-else class="empty-state">{{ t("waitingFfmpeg") }}</p>
      </div>
    </article>
  </section>
</template>
