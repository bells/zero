import type { Tool } from "./scene.js";

const zh = navigator.language.startsWith("zh");
document.documentElement.lang = zh ? "zh-CN" : "en";
export const words = zh ? {
  capture: "截取主屏幕", recapture: "重新截图", opening: "正在截图…", empty: "截取主屏幕，然后拖动选择区域。",
  editing: "拖动裁剪或绘图。用「移动」拖动已有标注。", textHint: "输入标注文字后，在截图上点击放置。",
  pinHint: "预览窗口已置顶。", copy: "复制图片", save: "保存 PNG", pin: "置顶预览", unpin: "取消置顶", undo: "撤销",
  redo: "重做", resetCrop: "清除裁剪", color: "颜色", lineWidth: "线宽", annotation: "标注文字",
  tools: "编辑工具", preview: "截图预览", working: "正在导出…", copied: "已复制到剪贴板。", saved: "已保存 PNG。",
  cancelled: "已取消保存。", windowsCapture: "打开系统截图工具", windowsOpened: "已请求打开系统截图工具。",
  windowsFailed: "无法打开截图工具，请重试。", startup: "Snap 无法启动，请重新打开工具。",
  pinToolHint: "拖动框选要钉住的区域，钉图会连同标注一起显示。", pinWorking: "正在钉图…", pinned: "已钉图。",
  pinLimit: "钉图数量已达上限，请先关闭一个钉图。",
  ocrAction: "识别文字", ocrHint: "识别当前裁剪区域内的文字", ocrUnavailable: "此设备上无法识别文字。",
  ocrResult: "识别结果", ocrWorking: "正在准备识别…", ocrRecognizing: "正在识别…", ocrCancelled: "已取消识别。",
  ocrEmpty: "没有识别到文字。", ocrReview: "请核对识别结果后再复制。", ocrCopy: "复制文字", ocrCopied: "文字已复制。",
  ocrCopyFailed: "无法复制文字。", ocrClear: "清除", ocrCancel: "取消识别",
  ocrFailure: {
    busy: "识别器正忙，请稍后再试。", timeout: "识别超时，请缩小区域后重试。", providerUnavailable: "文字识别暂不可用。",
    invalidInput: "选择的区域无效。", resourceLimit: "识别结果过大，请缩小区域。", languageUnavailable: "不支持所请求的语言。",
    cancelled: "已取消识别。", recognitionFailed: "识别失败，请重试。", unsupportedPlatform: "此平台不支持文字识别。",
    unauthorized: "没有识别文字的权限。",
  },
  permission: "请在 macOS「系统设置 → 隐私与安全性 → 屏幕与系统音频录制」中允许此 Zero 应用，再试一次。",
  focus: "请先激活 Snap 窗口后再截图。", expired: "截图已过期，请重新截图。",
  busy: "另一个截图或导出正在进行，请稍后再试。", error: "操作失败，请重试。",
} : {
  capture: "Capture main display", recapture: "New capture", opening: "Capturing…", empty: "Capture the main display, then drag to select an area.",
  editing: "Drag to crop or draw. Use Move to reposition an annotation.", textHint: "Enter text, then click the screenshot to place it.",
  pinHint: "The preview stays above other windows.", copy: "Copy image", save: "Save PNG", pin: "Keep on top", unpin: "Unpin", undo: "Undo",
  redo: "Redo", resetCrop: "Clear crop", color: "Color", lineWidth: "Line width", annotation: "Annotation text",
  tools: "Editing tools", preview: "Captured screenshot", working: "Exporting…", copied: "Copied to the clipboard.", saved: "PNG saved.",
  cancelled: "Save cancelled.", windowsCapture: "Open Snipping Tool", windowsOpened: "Windows received the request to open Snipping Tool.",
  windowsFailed: "Couldn’t open Snipping Tool. Try again.", startup: "Snap could not start. Reopen the tool to retry.",
  pinToolHint: "Drag to select an area to pin. Pins include annotations.", pinWorking: "Pinning…", pinned: "Pinned.",
  pinLimit: "Too many pinned images. Close one first.",
  ocrAction: "Recognize text", ocrHint: "Recognize text inside the current crop", ocrUnavailable: "Text recognition is not available on this device.",
  ocrResult: "Recognized text", ocrWorking: "Preparing recognition…", ocrRecognizing: "Recognizing…", ocrCancelled: "Recognition cancelled.",
  ocrEmpty: "No text was recognized.", ocrReview: "Review the recognized text before copying.", ocrCopy: "Copy text", ocrCopied: "Text copied.",
  ocrCopyFailed: "Couldn’t copy the text.", ocrClear: "Clear", ocrCancel: "Cancel",
  ocrFailure: {
    busy: "The recognizer is busy. Try again in a moment.", timeout: "Recognition timed out. Try a smaller area.",
    providerUnavailable: "Text recognition is unavailable right now.", invalidInput: "The selected area is not valid.",
    resourceLimit: "The result is too large. Try a smaller area.", languageUnavailable: "The requested language is not supported.",
    cancelled: "Recognition cancelled.", recognitionFailed: "Recognition failed. Try again.",
    unsupportedPlatform: "Text recognition is not supported on this platform.", unauthorized: "Text recognition is not permitted.",
  },
  permission: "Allow this Zero app in macOS System Settings → Privacy & Security → Screen & System Audio Recording, then retry.",
  focus: "Activate the Snap window and try again.", expired: "This capture expired. Take a new screenshot.",
  busy: "A capture or export is already in progress. Try again in a moment.", error: "The operation failed. Try again.",
};

export const tools: Record<Tool, string> = zh ? {
  crop: "裁剪", move: "移动", rectangle: "矩形", ellipse: "椭圆", arrow: "箭头", pen: "画笔", text: "文字", mosaic: "马赛克", pin: "钉图",
} : {
  crop: "Crop", move: "Move", rectangle: "Rectangle", ellipse: "Ellipse", arrow: "Arrow", pen: "Pen", text: "Text", mosaic: "Mosaic", pin: "Pin",
};
