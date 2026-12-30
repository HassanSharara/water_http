use std::sync::atomic::{AtomicUsize, Ordering};
use crate::http::HttpSender;
#[cfg(feature = "enable_dynamic_body_cache")]
use crate::http::request::DynamicBodyMap;
use crate::http::status_code::HttpStatusCode;

/// Global cap on bytes held across all concurrent in-flight request bodies.
const MAX_INFLIGHT_BODY_BYTES: usize = 256 * 1024 * 1024;
static INFLIGHT_BODY_BYTES: AtomicUsize = AtomicUsize::new(0);

/// Tracks bytes reserved by a single `HttpContext` and releases them on drop.
/// Zero atomic operations when `reserved == 0` (e.g. GET requests or small inline POSTs).
pub(crate) struct BodyBudget {
    reserved: usize,
}

impl BodyBudget {
    #[inline(always)]
    pub(crate) const fn new() -> Self {
        Self { reserved: 0 }
    }

    #[inline(always)]
    pub(crate) fn try_reserve(&mut self, bytes: usize) -> bool {
        if bytes == 0 {
            return true;
        }
        let mut cur = INFLIGHT_BODY_BYTES.load(Ordering::Relaxed);
        loop {
            let Some(next) = cur.checked_add(bytes) else {
                return false;
            };
            if next > MAX_INFLIGHT_BODY_BYTES {
                return false;
            }
            match INFLIGHT_BODY_BYTES.compare_exchange_weak(
                cur,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    self.reserved += bytes;
                    return true;
                }
                Err(actual) => cur = actual,
            }
        }
    }

    #[inline(always)]
    pub(crate) fn absorb(&mut self, mut other: Self) {
        self.reserved += other.reserved;
        other.reserved = 0;
    }
}

impl Drop for BodyBudget {
    #[inline(always)]
    fn drop(&mut self) {
        if self.reserved > 0 {
            INFLIGHT_BODY_BYTES.fetch_sub(self.reserved, Ordering::Release);
            self.reserved = 0;
        }
    }
}

pub enum HeaderInterceptorApplyFor {
    All,
    Specific(HttpStatusCode),
}

impl HeaderInterceptorApplyFor {

    pub fn can_apply(&self,status:&HttpStatusCode)->bool{
        match self
        {
            HeaderInterceptorApplyFor::All => { true}
            HeaderInterceptorApplyFor::Specific(s) => {
                s.status == status.status
            }
        }
    }
}


pub(crate) type HeaderInterceptorFunction<const HEADER_SIZE:usize, const QUERY_SIZE: usize> =
    for<'a,'context> fn (&mut HttpSender<'a,'context,HEADER_SIZE,QUERY_SIZE>);
pub struct ContextAccessories<const HEADER_SIZE:usize, const QUERY_SIZE: usize> {
    pub (crate) initial_interceptor:Option<(HeaderInterceptorApplyFor,HeaderInterceptorFunction<HEADER_SIZE,QUERY_SIZE>)>,
    pub (crate) body_budget: BodyBudget,
    #[cfg(feature = "enable_dynamic_body_cache")]
    pub cached_body:Option<DynamicBodyMap>
}
impl <const HEADER_SIZE:usize, const QUERY_SIZE: usize>
ContextAccessories<HEADER_SIZE,QUERY_SIZE> {

    pub fn default() -> Self {
        #[cfg(not(feature = "enable_dynamic_body_cache"))]
        {
            return  ContextAccessories {
                initial_interceptor:None,
                body_budget: BodyBudget::new(),
            }
        }
        #[cfg(feature = "enable_dynamic_body_cache")]
        ContextAccessories {
            initial_interceptor:None,
            body_budget: BodyBudget::new(),
            cached_body:None
        }
    }


}

