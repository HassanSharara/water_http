#![allow(static_mut_refs)]
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use crate::server::capsule::WaterSingleFunction;
use crate::server::{CapsuleWaterController, MiddlewareCallback};
#[cfg(feature = "lazy_response")]
use crate::server::capsule::response_interceptors::InterceptorCallback;

/// Fast non-cryptographic hasher (FxHash) for static/dynamic route lookup.
#[derive(Default)]
pub struct FxHasher {
    hash: usize,
}

impl FxHasher {
    const K: usize = 0x517cc1b727220a95_u64 as usize;

    #[inline(always)]
    fn add_to_hash(&mut self, i: usize) {
        self.hash = self.hash.rotate_left(5).bitxor_mul(i, Self::K);
    }
}

trait BitXorMul {
    fn bitxor_mul(self, rhs: usize, k: usize) -> usize;
}

impl BitXorMul for usize {
    #[inline(always)]
    fn bitxor_mul(self, rhs: usize, k: usize) -> usize {
        (self ^ rhs).wrapping_mul(k)
    }
}

impl Hasher for FxHasher {
    #[inline(always)]
    fn finish(&self) -> u64 {
        self.hash as u64
    }

    #[inline(always)]
    fn write(&mut self, mut bytes: &[u8]) {
        #[cfg(target_pointer_width = "64")]
        while bytes.len() >= 8 {
            let chunk = u64::from_ne_bytes(bytes[..8].try_into().unwrap());
            self.add_to_hash(chunk as usize);
            bytes = &bytes[8..];
        }
        while bytes.len() >= 4 {
            let chunk = u32::from_ne_bytes(bytes[..4].try_into().unwrap());
            self.add_to_hash(chunk as usize);
            bytes = &bytes[4..];
        }
        if bytes.len() >= 2 {
            let chunk = u16::from_ne_bytes(bytes[..2].try_into().unwrap());
            self.add_to_hash(chunk as usize);
            bytes = &bytes[2..];
        }
        if let Some(&b) = bytes.first() {
            self.add_to_hash(b as usize);
        }
    }

    #[inline(always)]
    fn write_usize(&mut self, i: usize) {
        self.add_to_hash(i);
    }
}

pub type FxBuildHasher = BuildHasherDefault<FxHasher>;
pub type MatcherMap<K, V> = HashMap<K, V, FxBuildHasher>;

/// Zero-allocation stack storage for dynamic route parameters (`{id}`, `{*path}`).
#[derive(Clone, Copy, Debug)]
pub struct PathParams<'a> {
    len: u8,
    items: [(&'a str, &'a str); 8],
}

impl<'a> PathParams<'a> {
    #[inline(always)]
    pub const fn new() -> Self {
        Self {
            len: 0,
            items: [("", ""); 8],
        }
    }

    #[inline(always)]
    pub fn push(&mut self, key: &'a str, val: &'a str) {
        let idx = self.len as usize;
        if idx < 8 {
            self.items[idx] = (key, val);
            self.len += 1;
        }
    }

    #[inline(always)]
    pub fn get(&self, key: &str) -> Option<&'a str> {
        let mut i = 0;
        let n = self.len as usize;
        while i < n {
            if self.items[i].0 == key {
                return Some(self.items[i].1);
            }
            i += 1;
        }
        None
    }
}

#[cfg(not(feature = "thread_shared_struct"))]
pub struct CapsuleHolder<
    #[cfg(feature = "use_tokio_send")]
    H:'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    H:'static,

    const HS:usize,const QS:usize> {
    pub (crate) method:String,
    pub (crate)  controller:&'static CapsuleWaterController<H,HS,QS>,
    pub (crate)  func:&'static WaterSingleFunction<H, HS,QS >,
    pub (crate) father_middlewares:Vec<&'static MiddlewareCallback<H,HS,QS>>,
    #[cfg(feature = "lazy_response")]
    pub (crate) father_interceptors: Vec<&'static InterceptorCallback<H, HS, QS>>,
}

#[cfg(feature = "thread_shared_struct")]
pub struct CapsuleHolder<
    #[cfg(feature = "use_tokio_send")]
    H:'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    H:'static,
    #[cfg(feature = "use_tokio_send")]
    SHARED:Clone+'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    SHARED:Clone+'static ,
    const HS:usize,
    const QS:usize> {

    pub (crate) method:String,
    pub (crate) controller:&'static CapsuleWaterController<H,SHARED,HS,QS>,
    pub (crate) func:&'static WaterSingleFunction<H,SHARED, HS,QS, >,
    pub (crate) father_middlewares:Vec<&'static MiddlewareCallback<H,SHARED,HS,QS>>,
    #[cfg(feature = "lazy_response")]
    pub (crate) father_interceptors: Vec<&'static InterceptorCallback<H,SHARED,HS, QS>>,
}

// -------------------- Types --------------------
#[cfg(not(feature = "thread_shared_struct"))]
pub type PathHolder<H,const QS:usize,const HS:usize> = CapsuleHolder<H,QS,HS>;

#[cfg(feature = "thread_shared_struct")]
pub type PathHolder<H,SHARED,const QS:usize,const HS:usize> = CapsuleHolder<H,SHARED,QS,HS>;

#[cfg(feature = "thread_shared_struct")]
pub  type DynamicPathVec<H,SHARED,const QS:usize,const HS:usize> = Vec<(String, PathHolder<H,SHARED,QS,HS>)>;
#[cfg(not(feature = "thread_shared_struct"))]
pub type DynamicPathVec<H,const QS:usize,const HS:usize> = Vec<(String, PathHolder<H,QS,HS>)>;



#[cfg(feature = "thread_shared_struct")]
pub struct MatcherInitializer<'a,
    #[cfg(feature = "use_tokio_send")]
    H:'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    H:'static,
    #[cfg(feature = "use_tokio_send")]
    SHARED:Clone+'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    SHARED:Clone+'static ,
    const QS:usize,const HS:usize> {
    static_paths:&'a mut MatcherMap<String,Vec<PathHolder<H,SHARED,QS,HS>>>,
    dynamic_paths:&'a mut MatcherMap<usize,DynamicPathVec<H,SHARED,QS,HS>>,

}


#[cfg(not(feature = "thread_shared_struct"))]
pub struct MatcherInitializer<'a,
    #[cfg(feature = "use_tokio_send")]
    H:'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    H:'static,
    const QS:usize,const HS:usize> {
    static_paths:&'a mut MatcherMap<String,Vec<PathHolder<H,QS,HS>>>,
    dynamic_paths:&'a mut MatcherMap<usize,DynamicPathVec<H,QS,HS>>,
}


#[cfg(feature = "thread_shared_struct")]
#[derive(Clone)]
pub (crate) struct Matcher<
    #[cfg(feature = "use_tokio_send")]
    H:'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    H:'static,
    #[cfg(feature = "use_tokio_send")]
    SHARED:Clone+'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    SHARED:Clone+'static ,
    const QS:usize,const HS:usize> {
    pub(crate) static_paths:&'static  MatcherMap<String,Vec<PathHolder<H,SHARED,QS,HS>>>,
    pub(crate) dynamic_paths:&'static MatcherMap<usize,DynamicPathVec<H,SHARED,QS,HS>>,

}


#[cfg(feature = "thread_shared_struct")]
impl < #[cfg(feature = "use_tokio_send")]
H:'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    H:'static,
    #[cfg(feature = "use_tokio_send")]
    SHARED:Clone+'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    SHARED:Clone+'static ,const HS:usize,const QS:usize>  Matcher<H,SHARED,QS,HS> {

    #[inline(always)]
    pub fn clone(&self)->Matcher<H,SHARED,QS,HS>{
        Matcher {
            static_paths:self.static_paths,
            dynamic_paths:self.dynamic_paths
        }
    }

    #[inline(always)]
    pub fn new(
        static_paths:&'static  MatcherMap<String,Vec<PathHolder<H,SHARED,QS,HS>>>,
        dynamic_paths:&'static  MatcherMap<usize,DynamicPathVec<H,SHARED,QS,HS>>,
    )->Matcher<H,SHARED,QS,HS>{
        Matcher {
            static_paths,
            dynamic_paths
        }
    }

    #[inline(always)]
    pub fn match_path<'m, 'a>(
        &'m self,
        method: &str,
        path: &'a str,
    ) -> Option<(&'m PathHolder<H,SHARED, QS, HS>, Option<PathParams<'a>>)> {
        let path = path.split_once('?').map_or(path, |(p, _)| p).trim_matches('/');

        // 1️⃣ static
        if let Some(holders) = self.static_paths.get(path) {
            for holder in holders {
                if holder.method == method {
                    return Some((holder, None));
                }
            }
        }
        if self.dynamic_paths.is_empty() {
            return None;
        }
        let segment_count = path.split('/').count();

        // 2️⃣ dynamic
        if let Some(dynamic_vec) = self.dynamic_paths.get(&segment_count) {
            'outer: for (original_path, holder) in dynamic_vec {
                if holder.method != method {
                    continue 'outer;
                }
                let mut params = PathParams::new();
                let mut incoming_iter = path.split('/');
                let mut original_iter = original_path.split('/');

                while let (Some(opart), Some(ipart)) =
                    (original_iter.next(), incoming_iter.next())
                {
                    if opart.starts_with('{') && opart.ends_with('}') {
                        let name = &opart[1..opart.len() - 1];
                        params.push(name, ipart);
                    } else if opart != ipart {
                        continue 'outer;
                    }
                }

                if original_iter.next().is_none()
                    && incoming_iter.next().is_none()
                {
                    return Some((holder, Some(params)));
                }
            }
        }

        for check_count in (1..=segment_count).rev() {
            if let Some(dynamic_vec) = self.dynamic_paths.get(&check_count) {
                for (p, holder) in dynamic_vec {
                    if holder.method != method {
                        continue;
                    }
                    if p.contains(">>") || p.contains("/*") || p.contains("<<") {
                        let base_prefix = p.split('{').next().unwrap_or("");
                        if path.starts_with(base_prefix) {
                            if let Some(start_idx) = p.find('{') {
                                if let Some(end_idx) = p.find('}') {
                                    let mut params = PathParams::new();
                                    let param_key = &p[start_idx + 1..end_idx];

                                    let tail_value = &path[base_prefix.len()..];
                                    params.push(param_key, tail_value);
                                    return Some((holder, Some(params)));
                                }
                            }
                        }
                    }
                }
            }
        }
        None
    }
}



#[cfg(not(feature = "thread_shared_struct"))]
#[derive(Clone)]
pub struct Matcher<
    #[cfg(feature = "use_tokio_send")]
    H:'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    H:'static,
    const QS:usize,const HS:usize> {
    pub(crate) static_paths:&'static  MatcherMap<String,Vec<PathHolder<H,QS,HS>>>,
    pub(crate) dynamic_paths:&'static  MatcherMap<usize,DynamicPathVec<H,QS,HS>>,
}



#[cfg(not(feature = "thread_shared_struct"))]
impl <
    #[cfg(feature = "use_tokio_send")]
    H:'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    H:'static,
    const QS:usize,
    const HS:usize
>
Matcher<H,QS,HS> {

    #[inline(always)]
    pub fn clone(&self)->Matcher<H,QS,HS>{
        Matcher {
            static_paths:self.static_paths,
            dynamic_paths:self.dynamic_paths
        }
    }
    #[inline(always)]
    pub fn new(
        static_paths:&'static  MatcherMap<String,Vec<PathHolder<H,QS,HS>>>,
        dynamic_paths:&'static  MatcherMap<usize,DynamicPathVec<H,QS,HS>>,
    )->Matcher<H,QS,HS>{
        Matcher {
            static_paths,
            dynamic_paths
        }
    }
    #[inline(always)]
    pub fn match_path<'m, 'a>(
        &'m self,
        method: &str,
        path: &'a str,
    ) -> Option<(&'m PathHolder<H, QS, HS>, Option<PathParams<'a>>)> {
        let path = path.split_once('?').map_or(path, |(p, _)| p).trim_matches('/');

        // 1️⃣ static
        if let Some(holders) = self.static_paths.get(path) {
            for holder in holders {
                if holder.method == method {
                    return Some((holder, None));
                }
            }
        }
        if self.dynamic_paths.is_empty() {
            return None;
        }
        let segment_count = path.split('/').count();

        // 2️⃣ dynamic
        if let Some(dynamic_vec) = self.dynamic_paths.get(&segment_count) {
            'outer: for (original_path, holder) in dynamic_vec {
                if holder.method != method {
                    continue 'outer;
                }
                let mut params = PathParams::new();
                let mut incoming_iter = path.split('/');
                let mut original_iter = original_path.split('/');

                while let (Some(opart), Some(ipart)) =
                    (original_iter.next(), incoming_iter.next())
                {
                    if opart.starts_with('{') && opart.ends_with('}') {
                        let name = &opart[1..opart.len() - 1];
                        params.push(name, ipart);
                    } else if opart != ipart {
                        continue 'outer;
                    }
                }

                if original_iter.next().is_none()
                    && incoming_iter.next().is_none()
                {
                    return Some((holder, Some(params)));
                }
            }
        }

        for check_count in (1..=segment_count).rev() {
            if let Some(dynamic_vec) = self.dynamic_paths.get(&check_count) {
                for (p, holder) in dynamic_vec {
                    if holder.method != method {
                        continue;
                    }
                    if p.contains(">>") || p.contains("/*") || p.contains("<<") {
                        let base_prefix = p.split('{').next().unwrap_or("");
                        if path.starts_with(base_prefix) {
                            if let Some(start_idx) = p.find('{') {
                                if let Some(end_idx) = p.find('}') {
                                    let mut params = PathParams::new();
                                    let param_key = &p[start_idx + 1..end_idx];

                                    let tail_value = &path[base_prefix.len()..];
                                    params.push(param_key, tail_value);
                                    return Some((holder, Some(params)));
                                }
                            }
                        }
                    }
                }
            }
        }

        None
    }
}

#[cfg(not(feature = "thread_shared_struct"))]
impl <
    #[cfg(feature = "use_tokio_send")]
    H:'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    H:'static,
    const HS:usize,const QS:usize>  MatcherInitializer<'_,H,HS,QS> {

    pub fn format(
        prefix_string:&mut String,
        static_paths:& mut MatcherMap<String,Vec<PathHolder<H,HS,QS>>>,
        dynamic_paths:& mut MatcherMap<usize,DynamicPathVec<H,HS,QS>>,
        controller:&'static CapsuleWaterController<H,HS,QS>,
        mut father_controllers:Vec<&'static CapsuleWaterController<H,HS,QS>>
    ){

        if let Some(p) = controller.prefix.as_ref() {
            prefix_string.push_str("/");
            prefix_string.push_str(*p);
        }

        for (method,path,func) in &controller.functions {
            let mut controllers_vec:Vec<&'static CapsuleWaterController<H,HS,QS>> = vec![];
            for c in &father_controllers {
                controllers_vec.push(*c);
            }
            let path = format!("{prefix_string}/{path}").replace("//","/").trim_matches(|c| c=='/').to_string();
            let mut father_middlewares = vec![];
            #[cfg(feature = "lazy_response")]
            let mut father_interceptors = vec![];

            controller.push_all_ancestors_middlewares(&mut father_middlewares);
            #[cfg(feature = "lazy_response")]
            controller.push_all_ancestors_interceptors(&mut father_interceptors);

            #[cfg(feature = "lazy_response")]
            let holder = CapsuleHolder{
                method:method.split("_").next().unwrap().to_uppercase(),
                controller,
                func,
                father_middlewares,
                father_interceptors
            };
            #[cfg(not(feature = "lazy_response"))]
            let holder = CapsuleHolder{
                method:method.split("_").next().unwrap().to_uppercase(),
                controller,
                func,
                father_middlewares,
            };

            if path.contains("{") || path.contains("}") {
                let s = path.split("/").count();
                dynamic_paths.entry(s).or_default().push((path, holder));
            } else {
                static_paths.entry(path).or_default().push(holder);
            }
        }
        father_controllers.push(controller);

        for child in &controller.children {
            let mut controllers_vec:Vec<&'static CapsuleWaterController<H,HS,QS>> = vec![];
            for c in &father_controllers {
                controllers_vec.push(*c);
            }
            Self::format(
                prefix_string,
                static_paths,
                dynamic_paths,
                child,
                controllers_vec
            )
        }
    }


    pub (crate) fn serialize<'a>(
        static_paths:&'a mut MatcherMap<String,Vec<PathHolder<H,HS,QS>>>,
        dynamic_paths:&'a mut MatcherMap<usize,DynamicPathVec<H,HS,QS>>,
        controller:&'static CapsuleWaterController<H,HS,QS>
    )->MatcherInitializer<'a,H,HS,QS>{
        let mut p = String::new();
        Self::format(

            &mut p,
            static_paths,
            dynamic_paths,
            controller,
            vec![]
        );

        let res = MatcherInitializer {static_paths,dynamic_paths};

        res
    }



    fn get_dynamic_vec(
        &mut self,
        len: usize,
    ) -> &mut DynamicPathVec<H, HS,QS, > {
        self.dynamic_paths.entry(len).or_insert_with(Vec::new)
    }

    pub fn save_path(
        &mut self,
        path: &str,
        path_holder: PathHolder<H,  HS,QS>,
    ) {
        let path = path.trim_matches('/');

        if path.contains('{') || path.contains("/:") {
            let count = path.split('/').count();
            let v = self.get_dynamic_vec(count);
            v.push((path.to_string(), path_holder));
            return;
        }

        self.static_paths.entry(path.to_string()).or_default().push(path_holder);
    }

}


#[cfg(feature = "thread_shared_struct")]
impl <
    #[cfg(feature = "use_tokio_send")]
    H:'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    H:'static,
    #[cfg(feature = "use_tokio_send")]
    SHARED:Clone+'static + Send,
    #[cfg(not(feature = "use_tokio_send"))]
    SHARED:Clone+'static ,
    const QS:usize,const HS:usize>  MatcherInitializer<'_,H,SHARED,HS,QS> {

    pub fn format(
        prefix_string:&mut String,
        static_paths:& mut MatcherMap<String,Vec<PathHolder<H,SHARED,HS,QS>>>,
        dynamic_paths:& mut MatcherMap<usize,DynamicPathVec<H,SHARED,HS,QS>>,
        controller:&'static CapsuleWaterController<H,SHARED,HS,QS>,
      ){

        if let Some(p) = controller.prefix.as_ref() {
            prefix_string.push_str("/");
            prefix_string.push_str(*p);}

        for (method,path,func) in &controller.functions {
            let path = format!("{prefix_string}/{path}").replace("//","/").trim_matches(|c| c=='/').to_string();
            let mut father_middlewares = vec![];
            #[cfg(feature = "lazy_response")]
            let mut father_interceptors = vec![];

            controller.push_all_ancestors_middlewares(&mut father_middlewares);
            #[cfg(feature = "lazy_response")]
            controller.push_all_ancestors_interceptors(&mut father_interceptors);

            #[cfg(feature = "lazy_response")]
            let holder = CapsuleHolder{
                method:method.split("_").next().unwrap().to_uppercase(),
                controller,
                func,
                father_middlewares,
                father_interceptors
            };
            #[cfg(not(feature = "lazy_response"))]
            let holder = CapsuleHolder{
                method:method.split("_").next().unwrap().to_uppercase(),
                controller,
                func,
                father_middlewares,
            };

            if path.contains("{") || path.contains("}") {
                let s = path.split("/").count();
                dynamic_paths.entry(s).or_default().push((path, holder));
            } else {
                static_paths.entry(path).or_default().push(holder);
            }
        }

        for child in &controller.children {

            Self::format(
                prefix_string,
                static_paths,
                dynamic_paths,
                child,
            )
        }
    }


    pub (crate) fn serialize<'a>(
        static_paths:&'a mut MatcherMap<String,Vec<PathHolder<H,SHARED,HS,QS>>>,
        dynamic_paths:&'a mut MatcherMap<usize,DynamicPathVec<H,SHARED,HS,QS>>,
        controller:&'static CapsuleWaterController<H,SHARED,HS,QS>
    )->MatcherInitializer<'a,H,SHARED,HS,QS>{
        let mut p = String::new();
        Self::format(

            &mut p,
            static_paths,
            dynamic_paths,
            controller,
        );

        let res = MatcherInitializer {static_paths,dynamic_paths};

        res
    }



    fn get_dynamic_vec(
        &mut self,
        len: usize,
    ) -> &mut DynamicPathVec<H, SHARED,  HS,QS> {
        self.dynamic_paths.entry(len).or_insert_with(Vec::new)
    }

    pub fn save_path(
        &mut self,
        path: &str,
        path_holder: PathHolder<H, SHARED, HS,QS>,
    ) {
        let path = path.trim_matches('/');

        if path.contains('{') || path.contains("/:") {
            let count = path.split('/').count();
            let v = self.get_dynamic_vec(count);
            v.push((path.to_string(), path_holder));
            return;
        }

        self.static_paths.entry(path.to_string()).or_default().push(path_holder);
    }

}


