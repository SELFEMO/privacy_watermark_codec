import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { verifySourceBundle } from "./sources.mjs";

const repo = "SELFEMO/privacy_watermark_codec";
const { version } = JSON.parse(readFileSync(new URL("../../src-tauri/tauri.conf.json", import.meta.url)));
const tag = process.argv[2];
if (tag !== "release-v" + version) throw new Error("Expected release-v" + version);

const bundle = await verifySourceBundle();
const gh = args => JSON.parse(execFileSync("gh", args, { encoding: "utf8" }));
const draft = gh(["release", "view", tag, "--repo", repo, "--json", "tagName,isDraft,isPrerelease,assets,body"]);
if (draft.tagName !== tag || !draft.isDraft || draft.isPrerelease) {
  throw new Error("Only an unpublished stable release draft can be checked.");
}
const ref = gh(["api", `repos/${repo}/contents/src-tauri/vendor/ffmpeg/source/bundle.json?ref=refs/tags/${tag}`]);
const tagged = JSON.parse(Buffer.from(ref.content, "base64").toString("utf8"));
const item = draft.assets.find(asset => asset.name === bundle.file);
if (tagged.file !== bundle.file || tagged.sha256 !== bundle.sha256 ||
    item?.state !== "uploaded" || item.digest !== "sha256:" + bundle.sha256) {
  throw new Error("The tag, draft attachment and local source bundle must match: " + bundle.file);
}
if (!draft.body?.includes(bundle.file)) {
  throw new Error("List the corresponding source archive next to the installer instructions: " + bundle.file);
}
console.log("Draft and tag match", bundle.file, bundle.sha256);
