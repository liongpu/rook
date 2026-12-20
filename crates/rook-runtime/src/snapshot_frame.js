// Build-time only: original JS wrappers, no embedder callbacks or page input.
// Pre-bind reads provide only Document id0 and static Rust CSS property names.
(domBootstrap, fetchBootstrap, styleProperties) => {
    'use strict';
    let bound=false;
    const callbacks={__proto__:null,flush:null,microtask:null,dom:null,storage:null,cookie:null,fetch:null};
    const unavailable=kind=>{throw new Error('Native callback before snapshot hydration: '+kind);};
    globalThis.__rook_flush_scripts=()=>bound?callbacks.flush():unavailable('flush');
    globalThis.__rook_queue_microtask=fn=>bound?callbacks.microtask(fn):unavailable('microtask');
    globalThis.__rook_dom=(kind,id,a,b,state,hostCheck)=>{
        if(bound)return callbacks.dom(kind,id,a,b,state,hostCheck);
        if(kind==='info'&&id===0)return {__proto__:null,type:9};
        if(kind==='style_properties'&&id===0)return styleProperties;
        return unavailable('DOM '+kind);
    };
    globalThis.__rook_storage=(kind,area,a,b)=>bound?callbacks.storage(kind,area,a,b):unavailable('storage');
    globalThis.__rook_cookie=(set,value)=>bound?callbacks.cookie(set,value):unavailable('cookie');
    globalThis.__rook_fetch=(kind,value)=>bound?callbacks.fetch(kind,value):unavailable('fetch');
    const lifecycle=domBootstrap(),fetchControl=fetchBootstrap();
    if(typeof lifecycle!=='function'||typeof fetchControl!=='function')throw new Error('Invalid snapshot bootstrap controllers');
    for(const name of ['__rook_dom','__rook_fetch','__rook_flush_scripts','__rook_queue_microtask','__rook_storage','__rook_cookie','__rook_form_entries','__rook_set_history_fetch_brand']){
        if(Object.getOwnPropertyDescriptor(globalThis,name)!==undefined)throw new Error('Snapshot bridge retained on global object');
    }
    // No public global retains this binder. V8 context data is consumed once by
    // Rust before any page code. Fixed arguments avoid page-overridable iterators.
    return function(flush,microtask,dom,storage,cookie,fetch){
        if(bound||typeof flush!=='function'||typeof microtask!=='function'||typeof dom!=='function'||typeof storage!=='function'||typeof cookie!=='function'||typeof fetch!=='function')throw new TypeError('Invalid snapshot hydration');
        callbacks.flush=flush;callbacks.microtask=microtask;callbacks.dom=dom;callbacks.storage=storage;callbacks.cookie=cookie;callbacks.fetch=fetch;
        bound=true;
        // Context::from_snapshot creates a fresh global proxy. Weak branding
        // and bound Window methods must name that current proxy, not the one
        // used while producing the image. No page code has run yet.
        lifecycle('hydrate_snapshot');
        return [lifecycle,fetchControl];
    };
}
