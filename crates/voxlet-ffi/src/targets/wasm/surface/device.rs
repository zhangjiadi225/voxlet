//! A stage and a compositor can mount concurrently on the same WebGPU device.
//! Each canvas still owns its surface, renderer, resources and frame state.
use std::{
    cell::{OnceCell, RefCell},
    rc::{Rc, Weak},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;
use web_sys::js_sys::Promise;

thread_local! {
    static CURRENT: RefCell<Weak<SharedDevice>> = const { RefCell::new(Weak::new()) };
}

pub(in crate::targets::wasm) struct SharedDevice {
    pub instance: wgpu::Instance,
    opening: OnceCell<Promise>,
    ready: OnceCell<Connection>,
    lost: Arc<AtomicBool>,
}

pub(super) struct Connection {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Drop for Connection {
    fn drop(&mut self) {
        // WebGPU's wgpu handle drop alone waits for browser garbage collection.
        self.device.destroy();
    }
}

impl SharedDevice {
    pub(super) fn current() -> Rc<Self> {
        CURRENT.with_borrow_mut(|slot| {
            if let Some(shared) = slot
                .upgrade()
                .filter(|gpu| !gpu.lost.load(Ordering::Relaxed))
            {
                return shared;
            }
            let shared = Rc::new(Self {
                instance: wgpu::Instance::new(wgpu::InstanceDescriptor {
                    backends: wgpu::Backends::BROWSER_WEBGPU,
                    ..wgpu::InstanceDescriptor::new_without_display_handle()
                }),
                opening: OnceCell::new(),
                ready: OnceCell::new(),
                lost: Arc::new(AtomicBool::new(false)),
            });
            *slot = Rc::downgrade(&shared);
            shared
        })
    }

    pub(super) async fn connect(
        self: &Rc<Self>,
        surface: &wgpu::Surface<'_>,
    ) -> Result<&Connection, JsValue> {
        if self.ready.get().is_none() {
            // Publish the same request before yielding to another canvas. The
            // promise carries no GPU handles and never keeps a canvas alive.
            let opening = self.opening.get_or_init(|| {
                let shared = Rc::downgrade(self);
                let request = self.instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(surface),
                    ..Default::default()
                });
                future_to_promise(async move {
                    let adapter = request.await.map_err(|e| {
                        JsValue::from_str(&format!("No WebGPU adapter available: {e}"))
                    })?;
                    let (device, queue) = adapter
                        .request_device(&wgpu::DeviceDescriptor {
                            label: Some("voxlet-web-device"),
                            required_features: wgpu::Features::empty(),
                            required_limits: wgpu::Limits::default()
                                .using_resolution(adapter.limits()),
                            memory_hints: wgpu::MemoryHints::Performance,
                            ..Default::default()
                        })
                        .await
                        .map_err(|e| JsValue::from_str(&e.to_string()))?;
                    let connection = Connection {
                        adapter,
                        device,
                        queue,
                    };
                    if let Some(shared) = shared.upgrade() {
                        // The old device may report loss after its replacement
                        // has mounted. Invalidate only this generation.
                        let lost = shared.lost.clone();
                        connection.device.set_device_lost_callback(move |_, _| {
                            lost.store(true, Ordering::Relaxed);
                        });
                        let _ = shared.ready.set(connection);
                    }
                    Ok(JsValue::UNDEFINED)
                })
            });
            opening.clone().await.inspect_err(|_| {
                self.lost.store(true, Ordering::Relaxed);
            })?;
        }
        self.ready
            .get()
            .filter(|_| !self.lost.load(Ordering::Relaxed))
            .ok_or_else(|| JsValue::from_str("WebGPU device lost during canvas initialization"))
    }
}
