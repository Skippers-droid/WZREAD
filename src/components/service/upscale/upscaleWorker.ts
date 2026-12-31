/// <reference lib="webworker" />
import { CNNx2M } from 'anime4k-webgpu';

export interface UpscaleJob {
  type: 'job';
  id: number;
  bitmap: ImageBitmap;
  mode: 'webgpu' | 'cpu';
}

export interface CancelMessage {
  type: 'cancel';
  ids: number[];
}

export type WorkerRequest = UpscaleJob | CancelMessage;

export interface UpscaleResult {
  type: 'result';
  id: number;
  canvas: OffscreenCanvas;
  width: number;
  height: number;
  ms: number;
}

export interface UpscaleFailure {
  type: 'error';
  id: number;
  message: string;
}

export type WorkerResponse = UpscaleResult | UpscaleFailure;

const TILE = 512;
const OVERLAP = 16;

let device: GPUDevice | null = null;
let deviceLostHandled = false;
let cancelled = new Set<number>();
self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const data = event.data;
  if (data.type === 'cancel') {
    for (const id of data.ids) cancelled.add(id);
    return;
  }
  const job = data;
  cancelled.delete(job.id);
  const started = performance.now();
  try {
    const result =
      job.mode === 'cpu'
        ? await upscaleCpu(job.bitmap, () => cancelled.has(job.id))
        : await upscaleWithFallback(job.bitmap, () => cancelled.has(job.id));
    if (cancelled.has(job.id)) {
      job.bitmap.close();
      return;
    }
    const response: UpscaleResult = {
      type: 'result',
      id: job.id,
      canvas: result.canvas,
      width: result.width,
      height: result.height,
      ms: performance.now() - started,
    };
    (self as unknown as Worker).postMessage(response, [result.canvas]);
  } catch (error) {
    const response: UpscaleFailure = {
      type: 'error',
      id: job.id,
      message: error instanceof Error ? error.message : String(error),
    };
    (self as unknown as Worker).postMessage(response);
  } finally {
    job.bitmap.close();
  }
};

async function acquireDevice(): Promise<GPUDevice> {
  if (device) return device;
  const adapter = await navigator.gpu.requestAdapter();
  if (!adapter) throw new Error('WebGPU adapter unavailable');
  const next = await adapter.requestDevice();
  device = next;
  deviceLostHandled = false;
  next.lost.then((info) => {
    if (device === next) {
      device = null;
    }
    deviceLostHandled = true;
    console.warn('GPU device lost', info.reason);
  });
  return device;
}

// Runs the WebGPU upscaler. If the device is lost mid-job, clear the cached
// device, re-acquire it and retry the job once. If it fails again, fall back to
// the CPU upscaler so the user still gets a result instead of an error page.
async function upscaleWithFallback(
  bitmap: ImageBitmap,
  isCancelled: () => boolean,
): Promise<{ canvas: OffscreenCanvas; width: number; height: number }> {
  let attempts = 0;
  // Capture the device reference used for the first attempt so we can detect a
  // lost-device error even after `acquireDevice` has replaced `device`.
  let usedDevice: GPUDevice | null = null;
  for (;;) {
    try {
      usedDevice = await acquireDevice();
      return await upscaleWebgpu(bitmap, isCancelled);
    } catch (error) {
      const lost = deviceLostHandled && usedDevice !== null;
      if (lost && attempts === 0) {
        // Device was lost: force a fresh device and retry the job once.
        device = null;
        usedDevice = null;
        attempts += 1;
        continue;
      }
      if (attempts >= 1) {
        return await upscaleCpu(bitmap, isCancelled);
      }
      throw error;
    }
  }
}

const BLIT_WGSL = `
@group(0) @binding(0) var tex: texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  var p = array<vec2f, 3>(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
  return vec4f(p[i], 0, 1);
}

@fragment fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
  return clamp(textureLoad(tex, vec2u(pos.xy), 0), vec4f(0), vec4f(1));
}
`;

async function upscaleWebgpu(
  bitmap: ImageBitmap,
  isCancelled: () => boolean,
): Promise<{ canvas: OffscreenCanvas; width: number; height: number }> {
  const gpu = await acquireDevice();
  const width = bitmap.width;
  const height = bitmap.height;
  const outWidth = width * 2;
  const outHeight = height * 2;
  const canvas = new OffscreenCanvas(outWidth, outHeight);
  const context = canvas.getContext('2d');
  if (!context) throw new Error('2D context unavailable');

  const tileSize = TILE;
  const inputTexture = gpu.createTexture({
    size: [tileSize, tileSize],
    format: 'rgba8unorm',
    usage:
      GPUTextureUsage.TEXTURE_BINDING |
      GPUTextureUsage.COPY_DST |
      GPUTextureUsage.RENDER_ATTACHMENT,
  });
  let pipeline: CNNx2M | null = null;
  try {
    pipeline = new CNNx2M({ device: gpu, inputTexture });
    const blitModule = gpu.createShaderModule({ code: BLIT_WGSL });
    const blitPipeline = gpu.createRenderPipeline({
      layout: 'auto',
      vertex: { module: blitModule, entryPoint: 'vs' },
      fragment: { module: blitModule, entryPoint: 'fs', targets: [{ format: 'rgba8unorm' }] },
      primitive: { topology: 'triangle-list' },
    });
    const tileCanvas = new OffscreenCanvas(tileSize * 2, tileSize * 2);
    const tileContext = tileCanvas.getContext('webgpu');
    if (!tileContext) throw new Error('WebGPU context unavailable');
    tileContext.configure({ device: gpu, format: 'rgba8unorm', alphaMode: 'opaque' });

    const sampler = gpu.createSampler({ magFilter: 'linear', minFilter: 'linear' });

    for (let ty = 0; ty < height; ty += tileSize) {
      for (let tx = 0; tx < width; tx += tileSize) {
        if (isCancelled()) throw new Error('cancelled');
        const sx = Math.max(0, tx - OVERLAP);
        const sy = Math.max(0, ty - OVERLAP);
        const sw = Math.min(width, tx + tileSize + OVERLAP) - sx;
        const sh = Math.min(height, ty + tileSize + OVERLAP) - sy;
        if (sw <= 0 || sh <= 0) continue;

        gpu.queue.copyExternalImageToTexture(
          { source: bitmap, origin: [sx, sy] },
          { texture: inputTexture, origin: [0, 0] },
          [sw, sh],
        );

        const encoder = gpu.createCommandEncoder();
        pipeline.pass(encoder);
        const outputTexture = pipeline.getOutputTexture();
        const view = tileContext.getCurrentTexture().createView();
        const blit = encoder.beginRenderPass({
          colorAttachments: [
            {
              view,
              clearValue: { r: 0, g: 0, b: 0, a: 1 },
              loadOp: 'clear',
              storeOp: 'store',
            },
          ],
        });
        blit.setPipeline(blitPipeline);
        blit.setBindGroup(
          0,
          gpu.createBindGroup({
            layout: blitPipeline.getBindGroupLayout(0),
            entries: [{ binding: 0, resource: outputTexture.createView() }],
          }),
        );
        void sampler;
        blit.draw(3);
        blit.end();
        gpu.queue.submit([encoder.finish()]);

        const cropX = (tx - sx) * 2;
        const cropY = (ty - sy) * 2;
        const cropW = Math.min(tileSize * 2, outWidth - tx * 2);
        const cropH = Math.min(tileSize * 2, outHeight - ty * 2);
        const cropped = new OffscreenCanvas(cropW, cropH);
        const croppedContext = cropped.getContext('2d');
        if (!croppedContext) throw new Error('2D context unavailable');
        croppedContext.drawImage(tileCanvas, cropX, cropY, cropW, cropH, 0, 0, cropW, cropH);
        context.drawImage(cropped, tx * 2, ty * 2);
      }
    }
  } finally {
    inputTexture.destroy();
    pipeline = null;
  }
  return { canvas, width: outWidth, height: outHeight };
}

async function upscaleCpu(
  bitmap: ImageBitmap,
  isCancelled: () => boolean,
): Promise<{ canvas: OffscreenCanvas; width: number; height: number }> {
  const outWidth = bitmap.width * 2;
  const outHeight = bitmap.height * 2;
  const scaled = await createImageBitmap(bitmap, {
    resizeWidth: outWidth,
    resizeHeight: outHeight,
    resizeQuality: 'high',
  });
  const canvas = new OffscreenCanvas(outWidth, outHeight);
  const context = canvas.getContext('2d');
  if (!context) throw new Error('2D context unavailable');
  context.drawImage(scaled, 0, 0);
  scaled.close();

  const pass = 0.3;
  const image = context.getImageData(0, 0, outWidth, outHeight);
  const src = image.data;
  const out = new Uint8ClampedArray(src.length);
  for (let y = 0; y < outHeight; y++) {
    if (isCancelled()) throw new Error('cancelled');
    for (let x = 0; x < outWidth; x++) {
      const index = (y * outWidth + x) * 4;
      for (let c = 0; c < 3; c++) {
        const center = src[index + c];
        const left = x > 0 ? src[index - 4 + c] : center;
        const right = x < outWidth - 1 ? src[index + 4 + c] : center;
        const up = y > 0 ? src[index - outWidth * 4 + c] : center;
        const down = y < outHeight - 1 ? src[index + outWidth * 4 + c] : center;
        const blurred = (left + right + up + down) / 4;
        out[index + c] = center + (center - blurred) * (pass * 4);
      }
      out[index + 3] = src[index + 3];
    }
  }
  context.putImageData(new ImageData(out, outWidth, outHeight), 0, 0);
  return { canvas, width: outWidth, height: outHeight };
}
