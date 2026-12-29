import {createRequire} from 'node:module';
import assert from 'node:assert/strict';
import {mkdir} from 'node:fs/promises';
import path from 'node:path';
// 可选外部 Playwright 安装只服务于界面回归，避免运行应用时引入浏览器测试依赖。
// An optional external Playwright installation serves UI regression without adding a browser-test dependency to the running app.
const require=createRequire(process.env.PWC_PLAYWRIGHT_ROOT ? path.join(path.resolve(process.env.PWC_PLAYWRIGHT_ROOT),'package.json') : import.meta.url);
const {chromium}=require('playwright');
const browser=await chromium.launch({headless:true,...(process.env.PWC_BROWSER_EXECUTABLE ? {executablePath:process.env.PWC_BROWSER_EXECUTABLE} : {})});
const artifacts=process.env.PWC_UI_ARTIFACT_DIR || 'target/diagnostics';
await mkdir(artifacts,{recursive:true});
try {
const page=await browser.newPage({viewport:{width:1440,height:960}});
const errors=[];page.on('pageerror',error=>errors.push(error.message));
// 模拟原生桥接以控制乱序、取消和迟到事件，验证前端状态而不写入真实媒体。
// Mock the native bridge to control reordering, cancellation, and delayed events without writing real media.
await page.addInitScript(()=>{
 localStorage.setItem('pwc-language','zh');let n=0;const callbacks=new Map();const listeners=new Map();
 window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(event,id){
  listeners.get(event)?.delete(id);
  callbacks.delete(id);
 }};
 const emit=(name,payload)=>{for(const id of listeners.get(name)||[])callbacks.get(id)?.({event:name,id,payload});};
 window.__test={emit,requests:[],zooms:[],pending:null};
 window.__TAURI_INTERNALS__={metadata:{currentWindow:{label:'main'},currentWebview:{label:'main'}},transformCallback(callback){callbacks.set(++n,callback);return n;},unregisterCallback(id){callbacks.delete(id);},async invoke(command,args){
  if(command==='plugin:event|listen'){const list=listeners.get(args.event)||new Set();list.add(args.handler);listeners.set(args.event,list);return args.handler;}
  if(command==='plugin:window|scale_factor')return 1;
  if(command==='plugin:window|is_maximized')return false;
  if(command==='plugin:webview|set_webview_zoom'){window.__test.zooms.push(args.value);return;}
  if(command==='get_launch_context')return {files:[]};
  if(command==='get_release_metadata')return null;
  if(command==='plugin:dialog|open')return Array.from({length:1000},(_,i)=>`/test/photos/${i}.png`);
  if(command==='decode_media'){
   const request=args.request;window.__test.requests.push(request);
   const items=request.inputPaths.map((inputPath,i)=>{
    const timedOut=i===0&&request.recoveryMode!=='deep';
    return {
     inputPath,mediaType:'image',succeeded:!timedOut,
     error:timedOut?'已达到几何恢复时间上限；可选择深入恢复，超时不表示图片没有水印':null,
     ...(timedOut?{errorCode:'recovery_timeout'}:{}),
     text:timedOut?'':'temporary test',integrity:timedOut?'uncertain':'intact',
     fingerprintDistance:timedOut?null:0,correctedCodewords:0,
     frameCount:null,expectedFrameCount:null,validFrames:null,modifiedFrames:null,missingFrames:null,
     insertedFrames:null,deletedFrames:null,duplicateFrames:null,outOfOrderFrames:null,replacedFrames:null,
     unreadableFrames:null,transformedFrames:null,allFramesAuthenticated:null,uncertainFrames:null,
     tamperRegions:[],timelineAnomalies:[],
     syncRegistration:timedOut?null:{rotationDegrees:0,scale:1,translationX:0,translationY:0,score:1,shearX:0,mirrored:false},
    };
   });
   if(request.recoveryMode!=='deep'){
    window.__test.firstFailure={taskId:request.taskId,current:1,total:items.length,item:items[0]};
    emit('pwc-task-progress',{taskId:request.taskId,task:'decode',phase:'decoding-image',message:'正在检测图片',current:500,total:items.length,percent:50,outcome:'running'});
   }
   return await new Promise(resolve=>{window.__test.pending={resolve,request,items};setTimeout(()=>{for(let i=items.length-1;i>=0;i--)emit('pwc-decode-item',{taskId:request.taskId,current:i+1,total:items.length,item:items[i]});},20);});
  }
  if(command==='cancel_task'){
   const pending=window.__test.pending;
   if(!pending||pending.request.taskId!==args.request.taskId)return;
   const {request,items}=pending;
   setTimeout(()=>{
    emit('pwc-task-progress',{taskId:request.taskId,task:'decode',phase:'cancelled',message:'任务已取消',current:items.length,total:request.inputPaths.length,percent:99,outcome:'cancelled'});
   },250);
   return;
  }
  return null;
 }};
});
// 逆序接收 1000 项解码结果，首屏只渲染一页 50 项。
// Receive 1000 decode results in reverse order and render only the first 50-item page.
await page.goto(process.env.PWC_UI_URL || 'http://127.0.0.1:1420');
await page.locator('.tabs button').nth(1).click();
await page.locator('.decode-grid .file-picker:visible').first().click();
await page.locator('.decode-grid input[type=password]:visible').fill('temporary test password');
await page.locator('.decode-grid .primary:visible').click();
await page.locator('.result-count:visible').filter({hasText:'1000'}).waitFor();
assert.equal(await page.locator('.decode-item:visible').count(),50);
// 在取消终态与命令响应之间发送迟到进度，此时任务编号仍有效。
// Inject late progress between cancellation and the response while the task ID is still active.
await page.locator('.tabs button').first().click();
assert.equal(await page.locator('.global-task-bar').count(),1);
assert.ok((await page.locator('.encode-grid .primary').textContent()).includes('开始编码'));
await page.locator('.global-task-bar button').first().click();
assert.ok((await page.locator('.global-task-bar').textContent()).includes('正在取消'));
await page.locator('.global-task-bar .progress-card.cancelled').waitFor();
await page.evaluate(()=>window.__test.emit('pwc-task-progress',{taskId:window.__test.requests[0].taskId,task:'decode',phase:'geometry-search',message:'late running event',current:1,total:1000,percent:50,outcome:'running'}));
await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>resolve())));
assert.ok(await page.locator('.global-task-bar .progress-card.cancelled').isVisible());
const progressBar=page.locator('.global-task-bar [role="progressbar"]');
const beforeResponse=Number(await progressBar.getAttribute('aria-valuenow'));
await page.evaluate(()=>{const {resolve,items}=window.__test.pending;window.__test.pending=null;resolve({items,cancelled:true});});
await page.locator('.global-task-bar button').waitFor({state:'detached'});
const afterResponse=Number(await progressBar.getAttribute('aria-valuenow'));
assert.ok(afterResponse>0&&afterResponse===beforeResponse);
await page.locator('.tabs button').nth(1).click();
assert.equal(await page.locator('.decode-item:visible').count(),50);
// 移除单项再清空导入列表，结果仍能深入重试，旧失败事件不能覆盖成功结果。
// Remove one import and then clear the list. Deep retry must still work and survive a stale failure event.
const mediaImports=page.locator('.decode-grid [data-drop-target="decode-inputs"] + .imported-files');
await mediaImports.locator('summary:visible').click();
assert.equal(await mediaImports.locator('.imported-file-list li:visible').count(),50);
await mediaImports.locator('.imported-file-list button:visible').first().click();
assert.ok((await mediaImports.locator('summary:visible').textContent()).includes('999'));
await mediaImports.locator('.import-summary-head button:visible').click();
assert.equal(await mediaImports.isVisible(),false);
await page.locator('.decode-item button:visible').first().click();
await page.waitForFunction(()=>window.__test.requests.length===2);
await page.evaluate(()=>{const {resolve,items}=window.__test.pending;resolve({items,cancelled:false});});
await page.locator('.result-count:visible').filter({hasText:'成功 1000'}).waitFor();
assert.equal(await page.locator('.decode-item:visible').count(),50);
assert.equal(await page.evaluate(()=>window.__test.requests[1].recoveryMode),'deep');
await page.evaluate(()=>window.__test.emit('pwc-decode-item',window.__test.firstFailure));
await page.waitForTimeout(50);
assert.ok((await page.locator('.result-count:visible').textContent()).includes('成功 1000'));
await page.screenshot({path:path.join(artifacts,'ui-zh.png')});
// 切换英文并放大到 135%，检查窄视口下的窗口控件、单列滚动和密码框。
// Switch to English at 135% zoom and check window controls, single-column scrolling and password placement in narrow viewports.
await page.getByRole('button',{name:'EN',exact:true}).click();
for(let step=0;step<7;step++)await page.getByRole('button',{name:'Zoom in',exact:true}).click();
await page.waitForFunction(()=>window.__test.zooms.includes(1.35));
// 原生最小尺寸缩放到 135% 后按等效逻辑视口检查，再加一个更窄的压力场景。
// Check the logical viewport equivalent to the native minimum at 135% zoom, followed by a narrower stress case.
for(const viewport of [{width:830,height:563},{width:560,height:380}]){
 await page.setViewportSize(viewport);
 for(const button of await page.locator('.window-controls button').all()){
  const box=await button.boundingBox();assert.ok(box&&box.x>=0&&box.y>=0&&box.x+box.width<=viewport.width&&box.y+box.height<=viewport.height,'window control remains visible');
 }
 assert.equal(await page.locator('.decode-grid').evaluate(el=>getComputedStyle(el).gridTemplateColumns.split(' ').length),1);
 assert.ok(await page.locator('.decode-grid').evaluate(el=>el.scrollHeight>el.clientHeight),'single-column content scrolls rather than shrinking into clipped cards');
 const password=page.locator('.decode-grid input[type=password]:visible');
 await password.scrollIntoViewIfNeeded();
 const inputBox=await password.boundingBox();
 const cardBox=await password.locator('xpath=ancestor::article').boundingBox();
 assert.ok(inputBox&&cardBox&&inputBox.y>=cardBox.y&&inputBox.y+inputBox.height<=cardBox.y+cardBox.height,'credentials remain inside the visible card content');
 await page.locator('.decode-grid').evaluate(el=>{el.scrollTop=0;});
 await page.screenshot({path:path.join(artifacts,viewport.width===830?'ui-en-zoom.png':'ui-en-narrow.png')});
}
assert.deepEqual(errors,[]);
console.log('UI checks passed: 1000 reverse-order results, 50 cards/page, file removal, tab switching, confirmed cancellation, stale events, deep retry after clearing imports, English narrow viewport and window controls');
} finally {
  await browser.close();
}
