// Same-origin HTTP JSON and frame image client for the particle editor UI.

const API_TIMEOUT_MS = 20_000;
const PLAN_TIMEOUT_MS = 60_000;
const IMAGE_TIMEOUT_MS = 20_000;

/**
 * Resolve a URL against the current document and enforce same-origin access.
 * @param {string} target
 * @returns {string}
 */
function resolveSameOrigin(target) {
  const resolved = new URL(String(target), window.location.href);
  if (resolved.origin !== window.location.origin) {
    throw new Error("仅允许同源请求");
  }
  return resolved.href;
}

/**
 * Select an appropriate request timeout based on the target endpoint.
 * @param {string} resolvedUrl
 * @returns {number}
 */
function timeoutForPath(resolvedUrl) {
  const { pathname } = new URL(resolvedUrl);
  if (pathname === "/plan" || pathname.endsWith("/plan")) {
    return PLAN_TIMEOUT_MS;
  }
  return API_TIMEOUT_MS;
}

/**
 * Execute fetch with an AbortController timeout and concise error reporting.
 * @param {string} url
 * @param {RequestInit} options
 * @param {number} timeoutMs
 * @returns {Promise<Response>}
 */
async function fetchWithTimeout(url, options, timeoutMs) {
  const controller = new AbortController();
  const timer = window.setTimeout(() => controller.abort(), timeoutMs);
  try {
    return await fetch(url, {
      ...options,
      signal: controller.signal,
    });
  } catch (err) {
    if (err && err.name === "AbortError") {
      throw new Error("请求超时");
    }
    throw new Error("网络请求失败");
  } finally {
    window.clearTimeout(timer);
  }
}

/**
 * Send a same-origin JSON POST request and return the parsed payload.
 * Throws a concise Error when HTTP status is not OK or payload.ok is not true.
 * @param {string} path
 * @param {unknown} body
 * @returns {Promise<any>}
 */
export async function post(path, body) {
  const url = resolveSameOrigin(path);
  const timeoutMs = timeoutForPath(url);
  const response = await fetchWithTimeout(
    url,
    {
      method: "POST",
      credentials: "same-origin",
      cache: "no-store",
      headers: {
        "Content-Type": "application/json; charset=utf-8",
        Accept: "application/json",
      },
      body: JSON.stringify(body ?? {}),
    },
    timeoutMs,
  );

  let data = null;
  try {
    data = await response.json();
  } catch {
    if (!response.ok) {
      throw new Error(`请求失败 (${response.status})`);
    }
    throw new Error("响应格式无效");
  }

  if (!response.ok || !data || data.ok !== true) {
    const message =
      data && typeof data.error === "string" && data.error.trim()
        ? data.error.trim()
        : response.ok
          ? "请求未成功"
          : `请求失败 (${response.status})`;
    throw new Error(message);
  }

  return data;
}

/**
 * Decode a Blob into an HTMLImageElement as a fallback when createImageBitmap is unavailable.
 * @param {Blob} blob
 * @returns {Promise<HTMLImageElement>}
 */
async function decodeBlobAsImageElement(blob) {
  const objectUrl = URL.createObjectURL(blob);
  try {
    const img = new Image();
    img.decoding = "async";
    img.src = objectUrl;
    if (typeof img.decode === "function") {
      await img.decode();
    } else {
      await new Promise((resolve, reject) => {
        img.onload = () => resolve();
        img.onerror = () => reject(new Error("图像解码失败"));
      });
    }
    return img;
  } catch {
    throw new Error("图像解码失败");
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}

/**
 * Fetch a same-origin frame image with cache disabled and decode it into
 * an ImageBitmap (or HTMLImageElement fallback).
 * @param {string} url
 * @returns {Promise<ImageBitmap | HTMLImageElement>}
 */
export async function image(url) {
  const resolvedUrl = resolveSameOrigin(url);
  const response = await fetchWithTimeout(
    resolvedUrl,
    {
      method: "GET",
      credentials: "same-origin",
      cache: "no-store",
    },
    IMAGE_TIMEOUT_MS,
  );

  if (!response.ok) {
    throw new Error(`帧读取失败 (${response.status})`);
  }

  const blob = await response.blob();
  if (typeof createImageBitmap === "function") {
    try {
      return await createImageBitmap(blob);
    } catch {
      throw new Error("图像解码失败");
    }
  }

  return decodeBlobAsImageElement(blob);
}
