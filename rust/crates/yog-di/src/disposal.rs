//! Explicit, resumable lifetime teardown. A cancelled wait leaves the same
//! pinned disposer in the lifetime owner; the next wait resumes it.

use std::{
    any::Any,
    future::poll_fn,
    panic::{AssertUnwindSafe, catch_unwind},
    task::Poll,
};

use crate::graph::{Entry, Erased, Slot};
use crate::{Error, ResolveFuture, ServiceKey};

pub(crate) type Disposer = Box<dyn Fn(Erased) -> ResolveFuture<'static, ()> + Send + Sync>;

pub(crate) struct Disposal {
    remaining: usize,
    current: Option<(ServiceKey, ResolveFuture<'static, ()>)>,
    failures: Vec<(ServiceKey, Error)>,
}

impl Disposal {
    pub(crate) fn new(count: usize) -> Self {
        Self {
            remaining: count,
            current: None,
            failures: Vec::new(),
        }
    }

    /// The caller has exclusive ownership of the slots. Consumer lifetimes
    /// drain before their dependencies, including after a reported error.
    pub(crate) async fn drain(
        &mut self,
        slots: &mut [Slot],
        entries: &[Entry],
        order: &[usize],
    ) -> Result<(), Error> {
        loop {
            if let Some((key, future)) = self.current.as_mut() {
                let key = *key;
                let result = poll_fn(|cx| {
                    match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(cx))) {
                        Ok(result) => result,
                        Err(payload) => Poll::Ready(Err(disposer_panic(key, &*payload))),
                    }
                })
                .await;
                if let Err(failure) = result {
                    self.failures.push((key, failure));
                }
                // Take the completed future before releasing it: a user
                // destructor may panic even after poll returned normally.
                let completed = self.current.take();
                self.drop_value(key, completed);
            }
            if self.remaining == 0 {
                return if self.failures.is_empty() {
                    Ok(())
                } else {
                    Err(Error::DisposalFailed(self.failures.clone()))
                };
            }
            self.remaining -= 1;
            let index = order[self.remaining];
            let Some(service) = slots[self.remaining].take() else {
                continue;
            };
            let key = entries[index].key;
            if let Some(dispose) = entries[index].dispose.as_ref() {
                match catch_unwind(AssertUnwindSafe(|| dispose(service))) {
                    Ok(future) => self.current = Some((key, future)),
                    Err(payload) => self.failures.push((key, disposer_panic(key, &*payload))),
                }
            } else {
                self.drop_value(key, service);
            }
        }
    }

    fn drop_value<T>(&mut self, key: ServiceKey, value: T) {
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
            self.failures.push((key, disposer_panic(key, &*payload)));
        }
    }
}

fn disposer_panic(key: ServiceKey, payload: &(dyn Any + Send)) -> Error {
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("non-string panic payload");
    Error::Disposer {
        service: key,
        message: message.to_string(),
    }
}
