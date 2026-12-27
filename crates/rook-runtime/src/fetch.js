// Private delivery closure. Rust owns request policy, credits and transport.
(() => {
    'use strict';
    const native=globalThis.__rook_fetch;delete globalThis.__rook_fetch;
    const formEntries=globalThis.__rook_form_entries;delete globalThis.__rook_form_entries;
    const historyBrand=globalThis.__rook_set_history_fetch_brand;delete globalThis.__rook_set_history_fetch_brand;
    const {Object,Reflect,String,Number,Array,Map,WeakMap,Promise,Uint8Array,ArrayBuffer,DataView,JSON,TypeError,RangeError,Event,EventTarget,DOMException}=globalThis;
    const apply=Reflect.apply,parse=JSON.parse,stringify=JSON.stringify,create=Object.create,define=Object.defineProperty,keys=Object.keys,setProto=Object.setPrototypeOf,arrayFrom=Array.from,arraySort=Array.prototype.sort,ownKeys=Reflect.ownKeys,ownDescriptor=Object.getOwnPropertyDescriptor;
    const weakGet=WeakMap.prototype.get,weakSet=WeakMap.prototype.set,mapGet=Map.prototype.get,mapSet=Map.prototype.set,mapDelete=Map.prototype.delete;
    const get=(m,k)=>apply(weakGet,m,[k]),put=(m,k,v)=>apply(weakSet,m,[k,v]);
    const mget=(m,k)=>apply(mapGet,m,[k]),mset=(m,k,v)=>apply(mapSet,m,[k,v]),mdel=(m,k)=>apply(mapDelete,m,[k]);
    const resolved=Promise.resolve.bind(Promise),rejected=Promise.reject.bind(Promise),op=(kind,value)=>native(kind,value);
    const dense=()=>setProto([],null),ownBytes=data=>data===null?null:setProto(data,null);
    const headers=new WeakMap(),bodies=new WeakMap(),requests=new WeakMap(),params=new WeakMap(),signals=new WeakMap(),controllers=new WeakMap(),pending=new Map(),blobs=new WeakMap(),streams=new WeakMap();
    const urls=new WeakMap(),paramOwners=new WeakMap(),iteratorSymbol=Symbol.iterator,urlStarts=String.prototype.startsWith,urlSlice=String.prototype.slice;
    const weakHas=WeakMap.prototype.has;
    historyBrand(value=>apply(weakHas,urls,[value])||apply(weakHas,headers,[value])||apply(weakHas,bodies,[value])||apply(weakHas,requests,[value])||apply(weakHas,params,[value])||apply(weakHas,signals,[value])||apply(weakHas,controllers,[value])||apply(weakHas,blobs,[value])||apply(weakHas,streams,[value]));
    const encodeBytes=data=>{let out='[';for(let i=0;i<data.length;i++)out+=(i?',':'')+data[i];return out+']';};
    const encodePairs=entries=>{let out='[';for(let i=0;i<entries.length;i++)out+=(i?',':'')+'['+stringify(entries[i][0])+','+stringify(entries[i][1])+']';return out+']';};
    const usv=value=>op('usv',`${value}`);
    const ps=value=>{const s=get(params,value);if(!s)throw new TypeError('Illegal URLSearchParams receiver');return s;};
    const urlState=value=>{const s=get(urls,value);if(!s)throw new TypeError('Illegal URL receiver');return s;};
    const urlOp=(kind,value)=>{try{const result=op(kind,value);return result!==null&&typeof result==='object'?ownBytes(result):result;}catch(error){const message=error.message;if(message&&apply(urlStarts,message,['QuotaExceededError:']))throw new DOMException(message,'QuotaExceededError');if(message&&apply(urlStarts,message,['TypeError:']))throw new TypeError(message);throw error;}};
    const editURL=(s,property,value)=>urlOp('url_set','{"href":'+stringify(s.record.href)+',"property":'+stringify(property)+',"value":'+stringify(value)+'}');
    const commitParams=(object,entries)=>{
        const encoded=op('params_encode',encodePairs(entries)),owner=get(paramOwners,object);
        const record=owner?editURL(owner,'search',encoded):null;
        if(owner)owner.record=record;
        put(params,object,entries);
    };
    const copyPairs=entries=>{const next=dense();for(let i=0;i<entries.length;i++)next[next.length]=entries[i];return next;};
    const iterable=(value,method)=>({__proto__:null,[iteratorSymbol]:()=>apply(method,value,[])});
    class URLSearchParams {
        constructor(init=''){
            let out=dense();
            if(init!==null&&(typeof init==='object'||typeof init==='function')){
                const method=init[iteratorSymbol];
                if(method!==undefined&&method!==null){
                    if(typeof method!=='function')throw new TypeError('Invalid URLSearchParams iterator');
                    for(const pair of iterable(init,method)){
                        if(out.length>=1024)throw new TypeError('URLSearchParams entry limit exceeded');
                        if(pair===null||(typeof pair!=='object'&&typeof pair!=='function'))throw new TypeError('URLSearchParams pair must be an object');
                        const values=dense();
                        for(const item of pair){if(values.length>=1024)throw new TypeError('URLSearchParams sequence limit exceeded');values[values.length]=usv(item);}
                        if(values.length!==2)throw new TypeError('URLSearchParams pair requires two items');out[out.length]=values;
                    }
                }else {const names=ownKeys(init);for(let i=0;i<names.length;i++){if(!ownDescriptor(init,names[i]).enumerable)continue;const name=usv(names[i]),value=usv(init[names[i]]);let found=false;for(let j=0;j<out.length;j++)if(out[j][0]===name){out[j]=[name,value];found=true;break;}if(!found){if(out.length>=1024)throw new TypeError('URLSearchParams entry limit exceeded');out[out.length]=[name,value];}}}
            }else {let text=usv(init);if(text[0]==='?')text=apply(urlSlice,text,[1]);out=ownBytes(op('params_parse',text));}
            commitParams(this,out);
        }
        get size(){return ps(this).length;}
        append(name,value){ps(this);if(arguments.length<2)throw new TypeError('Two arguments required');const k=usv(name),v=usv(value),next=copyPairs(ps(this));next[next.length]=[k,v];commitParams(this,next);}
        delete(name,value=undefined){ps(this);if(!arguments.length)throw new TypeError('Name required');const k=usv(name),v=value===undefined?undefined:usv(value),old=ps(this),next=dense();for(let i=0;i<old.length;i++)if(old[i][0]!==k||v!==undefined&&old[i][1]!==v)next[next.length]=old[i];commitParams(this,next);}
        get(name){ps(this);if(!arguments.length)throw new TypeError('Name required');const k=usv(name),s=ps(this);for(let i=0;i<s.length;i++)if(s[i][0]===k)return s[i][1];return null;}
        getAll(name){ps(this);if(!arguments.length)throw new TypeError('Name required');const k=usv(name),s=ps(this),out=[];for(let i=0;i<s.length;i++)if(s[i][0]===k)define(out,String(out.length),{value:s[i][1],enumerable:true,writable:true,configurable:true});return out;}
        has(name,value=undefined){ps(this);if(!arguments.length)throw new TypeError('Name required');const k=usv(name),v=value===undefined?undefined:usv(value),s=ps(this);for(let i=0;i<s.length;i++)if(s[i][0]===k&&(v===undefined||s[i][1]===v))return true;return false;}
        set(name,value){ps(this);if(arguments.length<2)throw new TypeError('Two arguments required');const k=usv(name),v=usv(value),s=ps(this),next=dense();let found=false;for(let i=0;i<s.length;i++){if(s[i][0]!==k)next[next.length]=s[i];else if(!found){next[next.length]=[k,v];found=true;}}if(!found)next[next.length]=[k,v];commitParams(this,next);}
        sort(){const next=copyPairs(ps(this));apply(arraySort,next,[(a,b)=>a[0]<b[0]?-1:a[0]>b[0]?1:0]);commitParams(this,next);}
        toString(){return op('params_encode',encodePairs(ps(this)));}
        entries(){ps(this);const object=this;return (function*(){for(let i=0;i<ps(object).length;i++){const e=ps(object)[i];yield [e[0],e[1]];}})();}
        keys(){ps(this);const object=this;return (function*(){for(let i=0;i<ps(object).length;i++)yield ps(object)[i][0];})();}
        values(){ps(this);const object=this;return (function*(){for(let i=0;i<ps(object).length;i++)yield ps(object)[i][1];})();}
        forEach(callback,thisArg=undefined){ps(this);if(typeof callback!=='function')throw new TypeError('Callback required');for(let i=0;i<ps(this).length;i++){const e=ps(this)[i];apply(callback,thisArg,[e[1],e[0],this]);}}
    }
    define(URLSearchParams.prototype,iteratorSymbol,{value:URLSearchParams.prototype.entries,writable:true,configurable:true});
    const urlString=value=>{const raw=`${value}`;try{return op('usv',raw);}catch{throw new DOMException('URL string byte limit exceeded','QuotaExceededError');}};
    const parseURL=(input,base,check=false)=>{
        input=urlString(input);base=base===undefined?null:urlString(base);
        return urlOp(check?'url_check':'url_parse','{"input":'+stringify(input)+',"base":'+stringify(base)+'}');
    };
    const installURL=(object,record)=>put(urls,object,{__proto__:null,record,params:null,owner:object});
    class URL {
        constructor(input,base=undefined){if(!arguments.length)throw new TypeError('URL input required');const record=parseURL(input,base);if(record===null)throw new TypeError('Invalid URL');installURL(this,record);}
        static canParse(input,base=undefined){if(!arguments.length)throw new TypeError('URL input required');return parseURL(input,base,true);}
        static parse(input,base=undefined){if(!arguments.length)throw new TypeError('URL input required');const record=parseURL(input,base);if(record===null)return null;const object=create(URL.prototype);installURL(object,record);return object;}
        get searchParams(){const s=urlState(this);if(s.params===null){const p=create(URLSearchParams.prototype);put(params,p,ownBytes(op('params_parse',s.record.query)));put(paramOwners,p,s);s.params=p;}return s.params;}
        toString(){return urlState(this).record.href;}
        toJSON(){return urlState(this).record.href;}
    }
    for(const property of ['href','origin','protocol','username','password','host','hostname','port','pathname','search','hash']){
        const descriptor={enumerable:true,configurable:true,get(){return urlState(this).record[property];}};
        if(property!=='origin')descriptor.set=function(value){const s=urlState(this);value=urlString(value);const record=editURL(s,property,value);let entries=null;if(s.params!==null&&(property==='href'||property==='search'||s.record.query!==record.query))entries=ownBytes(op('params_parse',record.query));s.record=record;if(entries!==null)put(params,s.params,entries);};
        define(URL.prototype,property,descriptor);
    }
    for(const cls of [URL,URLSearchParams])for(const property of Object.getOwnPropertyNames(cls.prototype))if(property!=='constructor')define(cls.prototype,property,{...Object.getOwnPropertyDescriptor(cls.prototype,property),enumerable:true});
    const abLength=Object.getOwnPropertyDescriptor(ArrayBuffer.prototype,'byteLength').get,isView=ArrayBuffer.isView;
    const typedProto=Object.getPrototypeOf(Uint8Array.prototype),typedBuffer=Object.getOwnPropertyDescriptor(typedProto,'buffer').get,typedOffset=Object.getOwnPropertyDescriptor(typedProto,'byteOffset').get,typedLength=Object.getOwnPropertyDescriptor(typedProto,'byteLength').get;
    const dataBuffer=Object.getOwnPropertyDescriptor(DataView.prototype,'buffer').get,dataOffset=Object.getOwnPropertyDescriptor(DataView.prototype,'byteOffset').get,dataLength=Object.getOwnPropertyDescriptor(DataView.prototype,'byteLength').get;
    const extractBody=value=>{
        if(value==null)return {data:null,type:null};
        const blob=get(blobs,value);
        if(blob){if(blob.bytes.length>65536)throw new TypeError('body size limit exceeded');const out=dense();for(let i=0;i<blob.bytes.length;i++)out[i]=blob.bytes[i];return {data:out,type:blob.type||null};}
        if(get(params,value))return {data:ownBytes(op('encode',op('params_encode',encodePairs(ps(value))))),type:'application/x-www-form-urlencoded;charset=UTF-8'};
        const form=formEntries(value);if(form!==null){const encoded=op('form_body',form);return {data:ownBytes(encoded.bytes),type:encoded.content_type};}
        let buffer=null,offset=0,length=0;
        try{length=apply(abLength,value,[]);buffer=value;}catch{}
        if(buffer===null&&apply(isView,ArrayBuffer,[value])){
            try{buffer=apply(typedBuffer,value,[]);offset=apply(typedOffset,value,[]);length=apply(typedLength,value,[]);}
            catch{buffer=apply(dataBuffer,value,[]);offset=apply(dataOffset,value,[]);length=apply(dataLength,value,[]);}
        }
        if(buffer!==null){if(length>65536)throw new TypeError('body size limit exceeded');const view=new Uint8Array(buffer,offset,length),out=dense();for(let i=0;i<length;i++)out[i]=view[i];return {data:out,type:null};}
        return {data:ownBytes(op('encode',`${value}`)),type:'text/plain;charset=UTF-8'};
    };
    const hstate=value=>{const state=get(headers,value);if(!state)throw new TypeError('Illegal Headers receiver');return state;};
    const name=value=>{value=`${value}`.toLowerCase();if(!/^[!#$%&'*+.^_`|~0-9a-z-]+$/.test(value))throw new TypeError('Invalid header name');return value;};
    const val=value=>{value=`${value}`.replace(/^[\t ]+|[\t ]+$/g,'');if(/[\r\n\0]/.test(value)||/[^\x00-\xff]/.test(value))throw new TypeError('Invalid header value');return value;};
    const headerGuard=(key,value)=>op('header','['+stringify(key)+','+stringify(value)+']');
    const change=(object,key,value,append)=>{
        const state=hstate(object);if(state.immutable)throw new TypeError('Immutable response headers');key=name(key);value=val(value);
        if(state.guard==='request'&&headerGuard(key,value).forbidden||state.guard==='response'&&(key==='set-cookie'||key==='set-cookie2'))return;
        const previous=state.values[key],combined=append&&previous!==undefined?previous+', '+value:value;
        if(state.guard==='request-no-cors'&&!headerGuard(key,combined).no_cors)return;
        const next=create(null),names=keys(state.values);let size=key.length+combined.length;
        for(let i=0;i<names.length;i++)if(names[i]!==key){next[names[i]]=state.values[names[i]];size+=names[i].length+next[names[i]].length;}
        if(names.length+(previous===undefined?1:0)>128||size>16384)throw new TypeError('Header size limit exceeded');
        next[key]=combined;state.values=next;
    };
    class Headers {
        constructor(init={}){
            put(headers,this,{values:create(null),immutable:false,guard:'none'});const previous=get(headers,init);
            if(previous){const names=keys(previous.values);for(let i=0;i<names.length;i++)change(this,names[i],previous.values[names[i]],false);}
            else if(init!=null&&typeof init[Symbol.iterator]==='function'){for(const pair of init){const values=apply(arrayFrom,Array,[pair]);if(values.length!==2)throw new TypeError('Header pair requires two items');change(this,values[0],values[1],true);}}
            else if(init!=null){const names=keys(Object(init));for(let i=0;i<names.length;i++)change(this,names[i],init[names[i]],true);}
        }
        get(key){if(!arguments.length)throw new TypeError('Name required');return hstate(this).values[name(key)]??null;}
        has(key){if(!arguments.length)throw new TypeError('Name required');return hstate(this).values[name(key)]!==undefined;}
        set(key,value){if(arguments.length<2)throw new TypeError('Two arguments required');change(this,key,value,false);}
        append(key,value){if(arguments.length<2)throw new TypeError('Two arguments required');change(this,key,value,true);}
        delete(key){if(!arguments.length)throw new TypeError('Name required');const state=hstate(this);if(state.immutable)throw new TypeError('Immutable response headers');key=name(key);if(state.guard==='request'&&headerGuard(key,'').forbidden||state.guard==='request-no-cors'&&!headerGuard(key,'').no_cors&&key!=='range')return;delete state.values[key];}
        *entries(){const state=hstate(this),names=keys(state.values);apply(arraySort,names,[]);for(let i=0;i<names.length;i++)yield [names[i],state.values[names[i]]];}
        *keys(){const names=keys(hstate(this).values);apply(arraySort,names,[]);for(let i=0;i<names.length;i++)yield names[i];}
        *values(){const state=hstate(this),names=keys(state.values);apply(arraySort,names,[]);for(let i=0;i<names.length;i++)yield state.values[names[i]];}
        forEach(callback,thisArg){const state=hstate(this),names=keys(state.values);apply(arraySort,names,[]);for(let i=0;i<names.length;i++)apply(callback,thisArg,[state.values[names[i]],names[i],this]);}
        [Symbol.iterator](){return apply(Headers.prototype.entries,this,[]);}
    }
    const copyHeaders=(init,guard)=>{const input=new Headers(init),out=new Headers();hstate(out).guard=guard;const s=hstate(input).values,names=keys(s);for(let i=0;i<names.length;i++)change(out,names[i],s[names[i]],false);return out;};
    const signalState=value=>{const state=get(signals,value);if(!state)throw new TypeError('Illegal AbortSignal receiver');return state;};
    const dispatch=EventTarget.prototype.dispatchEvent;
    const abort=(signal,reason)=>{const state=signalState(signal);if(state.aborted)return;state.aborted=true;state.reason=reason===undefined?new DOMException('The operation was aborted.','AbortError'):reason;const callbacks=state.callbacks;state.callbacks=dense();for(let i=0;i<callbacks.length;i++)callbacks[i]();apply(dispatch,signal,[new Event('abort')]);if(typeof signal.onabort==='function')apply(signal.onabort,signal,[new Event('abort')]);};
    const secret={};
    class AbortSignal extends EventTarget {
        constructor(key){super();if(key!==secret)throw new TypeError('Illegal constructor');put(signals,this,{aborted:false,reason:undefined,callbacks:dense()});this.onabort=null;}
        get aborted(){return signalState(this).aborted;}
        get reason(){return signalState(this).reason;}
        throwIfAborted(){const state=signalState(this);if(state.aborted)throw state.reason;}
        static abort(reason){const signal=new AbortSignal(secret);abort(signal,reason);return signal;}
    }
    class AbortController {
        constructor(){put(controllers,this,new AbortSignal(secret));}
        get signal(){const signal=get(controllers,this);if(!signal)throw new TypeError('Illegal AbortController receiver');return signal;}
        abort(reason){const signal=get(controllers,this);if(!signal)throw new TypeError('Illegal AbortController receiver');abort(signal,reason);}
    }
    const depend=source=>{const signal=new AbortSignal(secret);if(source!==null){const state=signalState(source);if(state.aborted)abort(signal,state.reason);else state.callbacks[state.callbacks.length]=()=>abort(signal,state.reason);}return signal;};
    const bodyState=(value,kind)=>{const state=get(bodies,value);if(!state||state.kind!==kind)throw new TypeError('Illegal '+kind+' receiver');return state;};
    const stateOf=value=>bodyState(value,'Response');
    const consume=(object,kind,convert)=>{const state=bodyState(object,kind);if(state.signal&&signalState(state.signal).aborted)return rejected(signalState(state.signal).reason);if(state.used)return rejected(new TypeError('Body has already been consumed'));if(state.data!==null)state.used=true;try{return resolved(convert(state.data??dense()));}catch(error){return rejected(error);}};
    const arrayBytes=data=>{const out=new Uint8Array(data.length);for(let i=0;i<data.length;i++)out[i]=data[i];return out;};
    const byteBuffer=Object.getOwnPropertyDescriptor(typedProto,'buffer').get;
    const decode=data=>op('decode',encodeBytes(data));
    const make=(data,meta,head,signal=null)=>{const response=create(Response.prototype);put(bodies,response,{kind:'Response',data:ownBytes(data),used:false,meta,headers:head,signal});return response;};
    const bodyStream=(owner,kind)=>{
        const state=bodyState(owner,kind);
        if(state.data===null)return null;
        if(state.stream)return state.stream;
        const data=arrayBytes(state.data);
        const s=new ReadableStream({
            start(controller){
                if(state.used){controller.close();return;}
                state.used=true;
                if(data.length>0)controller.enqueue(data);
                controller.close();
            }
        });
        state.stream=s;
        return s;
    };
    class ReadableStreamDefaultReader {
        constructor(stream){
            const s=get(streams,stream);
            if(!s)throw new TypeError('Illegal ReadableStream');
            if(s.locked)throw new TypeError('ReadableStream is locked');
            s.locked=true;
            this._stream=stream;
            this._state=s;
        }
        get closed(){return this._state.closedPromise;}
        read(){
            const s=this._state;
            if(!s)return rejected(new TypeError('Reader released'));
            if(s.errored)return rejected(s.error);
            if(s.queue.length>0)return resolved({value:s.queue.shift(),done:false});
            if(s.closed)return resolved({value:undefined,done:true});
            return new Promise((resolve,reject)=>s.waiters.push({resolve,reject}));
        }
        cancel(reason){
            const s=this._state;
            if(!s)return resolved(undefined);
            s.queue.length=0;s.closed=true;s.resolveClosed();
            for(const w of s.waiters.splice(0))w.resolve({value:undefined,done:true});
            return resolved(undefined);
        }
        releaseLock(){
            if(this._state){this._state.locked=false;this._state=null;}
        }
    }
    class ReadableStream {
        constructor(underlyingSource={}){
            let resolveClosed;
            const closedPromise=new Promise(r=>{resolveClosed=r;});
            const s={__proto__:null,queue:[],waiters:[],locked:false,closed:false,errored:false,error:undefined,closedPromise,resolveClosed};
            put(streams,this,s);
            const controller={
                enqueue(chunk){
                    if(s.closed||s.errored)throw new TypeError('ReadableStream is closed');
                    if(s.waiters.length>0){s.waiters.shift().resolve({value:chunk,done:false});}
                    else s.queue.push(chunk);
                },
                close(){
                    if(s.closed||s.errored)return;
                    s.closed=true;s.resolveClosed();
                    for(const w of s.waiters.splice(0))w.resolve({value:undefined,done:true});
                },
                error(err){
                    if(s.closed||s.errored)return;
                    s.errored=true;s.error=err;s.resolveClosed();
                    for(const w of s.waiters.splice(0))w.reject(err);
                }
            };
            if(underlyingSource&&typeof underlyingSource.start==='function')underlyingSource.start(controller);
        }
        get locked(){const s=get(streams,this);if(!s)throw new TypeError('Illegal ReadableStream receiver');return s.locked;}
        getReader(){return new ReadableStreamDefaultReader(this);}
        cancel(reason){const s=get(streams,this);if(!s)return rejected(new TypeError('Illegal ReadableStream receiver'));if(s.locked)return rejected(new TypeError('ReadableStream is locked'));s.queue.length=0;s.closed=true;s.resolveClosed();return resolved(undefined);}
    }
    class Blob {
        constructor(parts=[],options={}){
            const out=[];
            if(parts!==undefined&&parts!==null){
                for(const part of parts){
                    let chunk;
                    const existing=get(blobs,part);
                    if(existing){chunk=existing.bytes;}
                    else if(part instanceof Uint8Array){chunk=part;}
                    else if(ArrayBuffer.isView(part)){chunk=new Uint8Array(part.buffer,part.byteOffset,part.byteLength);}
                    else if(part instanceof ArrayBuffer){chunk=new Uint8Array(part);}
                    else{chunk=arrayBytes(ownBytes(op('encode',`${part}`)));}
                    if(out.length+chunk.length>262144)throw new RangeError('Blob byte limit exceeded');
                    for(let i=0;i<chunk.length;i++)out.push(chunk[i]);
                }
            }
            const rawType=options&&options.type!==undefined?`${options.type}`.toLowerCase():'';
            const type=/^[\x20-\x7e]*$/.test(rawType)?rawType:'';
            put(blobs,this,{__proto__:null,bytes:new Uint8Array(out),type});
        }
        get size(){const s=get(blobs,this);if(!s)throw new TypeError('Illegal Blob receiver');return s.bytes.length;}
        get type(){const s=get(blobs,this);if(!s)throw new TypeError('Illegal Blob receiver');return s.type;}
        text(){const s=get(blobs,this);if(!s)return rejected(new TypeError('Illegal Blob receiver'));const arr=dense();for(let i=0;i<s.bytes.length;i++)arr[i]=s.bytes[i];return resolved(decode(arr));}
        arrayBuffer(){const s=get(blobs,this);if(!s)return rejected(new TypeError('Illegal Blob receiver'));return resolved(s.bytes.slice().buffer);}
        bytes(){const s=get(blobs,this);if(!s)return rejected(new TypeError('Illegal Blob receiver'));return resolved(s.bytes.slice());}
        stream(){const s=get(blobs,this);if(!s)throw new TypeError('Illegal Blob receiver');const copy=s.bytes.slice();return new ReadableStream({start(c){if(copy.length)c.enqueue(copy);c.close();}});}
        slice(start=0,end=undefined,contentType=''){
            const s=get(blobs,this);if(!s)throw new TypeError('Illegal Blob receiver');
            const len=s.bytes.length;
            const a=start<0?Math.max(len+start,0):Math.min(start,len);
            const b=end===undefined?len:(end<0?Math.max(len+end,0):Math.min(end,len));
            return new Blob([s.bytes.slice(a,Math.max(a,b))],{type:contentType});
        }
    }
    class File extends Blob {
        constructor(bits,name,options={}){
            if(arguments.length<2)throw new TypeError('File requires bits and name');
            super(bits,options);
            this._name=`${name}`;
            this._lastModified=options&&options.lastModified!==undefined?Number(options.lastModified):Date.now();
        }
        get name(){return this._name;}
        get lastModified(){return this._lastModified;}
    }
    class EventSource extends EventTarget {
        constructor(url,init={}){
            super();
            if(!arguments.length)throw new TypeError('EventSource requires a URL');
            this._url=op('resolve',usv(url));
            this._withCredentials=Boolean(init&&init.withCredentials);
            this._readyState=0;
            this._controller=new AbortController();
            this.onopen=null;this.onmessage=null;this.onerror=null;
            const selfSrc=this;
            fetch(this._url,{
                method:'GET',
                headers:{'Accept':'text/event-stream'},
                credentials:this._withCredentials?'include':'same-origin',
                signal:this._controller.signal
            }).then(res=>{
                if(selfSrc._readyState===2)return;
                const ct=(res.headers.get('content-type')||'').toLowerCase();
                if(!res.ok||!ct.includes('text/event-stream')){
                    selfSrc._readyState=2;
                    const errEv=new Event('error');
                    apply(dispatch,selfSrc,[errEv]);
                    if(typeof selfSrc.onerror==='function')apply(selfSrc.onerror,selfSrc,[errEv]);
                    return;
                }
                selfSrc._readyState=1;
                const openEv=new Event('open');
                apply(dispatch,selfSrc,[openEv]);
                if(typeof selfSrc.onopen==='function')apply(selfSrc.onopen,selfSrc,[openEv]);
                return res.text().then(body=>{
                    if(selfSrc._readyState===2)return;
                    const lines=body.replace(/\r\n/g,'\n').replace(/\r/g,'\n').split('\n');
                    let eventName='message',dataLines=[],lastId='';
                    const origin=new URL(res.url||selfSrc._url).origin;
                    for(let i=0;i<lines.length;i++){
                        const line=lines[i];
                        if(line===''){
                            if(dataLines.length>0){
                                const payload=dataLines.join('\n');
                                const ev=typeof MessageEvent==='function'?new MessageEvent(eventName,{data:payload,origin,lastEventId:lastId}):new Event(eventName);
                                apply(dispatch,selfSrc,[ev]);
                                if(eventName==='message'&&typeof selfSrc.onmessage==='function')apply(selfSrc.onmessage,selfSrc,[ev]);
                            }
                            eventName='message';dataLines=[];
                            continue;
                        }
                        if(line[0]===':')continue;
                        const colon=line.indexOf(':');
                        const field=colon<0?line:line.slice(0,colon);
                        let val=colon<0?'':line.slice(colon+1);
                        if(val[0]===' ')val=val.slice(1);
                        if(field==='event')eventName=val||'message';
                        else if(field==='data')dataLines.push(val);
                        else if(field==='id'&&!val.includes('\0'))lastId=val;
                    }
                    if(dataLines.length>0){
                        const payload=dataLines.join('\n');
                        const ev=typeof MessageEvent==='function'?new MessageEvent(eventName,{data:payload,origin,lastEventId:lastId}):new Event(eventName);
                        apply(dispatch,selfSrc,[ev]);
                        if(eventName==='message'&&typeof selfSrc.onmessage==='function')apply(selfSrc.onmessage,selfSrc,[ev]);
                    }
                    selfSrc._readyState=2;
                });
            }).catch(()=>{
                if(selfSrc._readyState===2)return;
                selfSrc._readyState=2;
                const errEv=new Event('error');
                apply(dispatch,selfSrc,[errEv]);
                if(typeof selfSrc.onerror==='function')apply(selfSrc.onerror,selfSrc,[errEv]);
            });
        }
        get url(){return this._url;}
        get withCredentials(){return this._withCredentials;}
        get readyState(){return this._readyState;}
        close(){this._readyState=2;try{this._controller.abort();}catch{}}
    }
    EventSource.CONNECTING=0;EventSource.OPEN=1;EventSource.CLOSED=2;
    class Response {
        constructor(body=null,init={}){const status=Number(init.status??200);if(!Number.isInteger(status)||status<200||status>599)throw new RangeError('Invalid response status');const statusText=`${init.statusText??''}`;if(/[\r\n]/.test(statusText)||/[^\x00-\xff]/.test(statusText))throw new TypeError('Invalid status text');const head=copyHeaders(init.headers,'response'),extracted=extractBody(body);if(extracted.type!==null&&hstate(head).values['content-type']===undefined)change(head,'content-type',extracted.type,false);if(extracted.data!==null&&[204,205,304].includes(status))throw new TypeError('Null-body status with body');put(bodies,this,{kind:'Response',data:extracted.data,used:false,meta:{status,status_text:statusText,url:'',response_type:'default',redirected:false},headers:head,signal:null});}
        get status(){return stateOf(this).meta.status;}
        get statusText(){return stateOf(this).meta.status_text;}
        get ok(){const status=stateOf(this).meta.status;return status>=200&&status<=299;}
        get url(){return stateOf(this).meta.url;}
        get type(){return stateOf(this).meta.response_type;}
        get redirected(){return stateOf(this).meta.redirected;}
        get headers(){return stateOf(this).headers;}
        get bodyUsed(){return stateOf(this).used;}
        get body(){return bodyStream(this,'Response');}
        text(){return consume(this,'Response',decode);}
        json(){return consume(this,'Response',data=>parse(decode(data)));}
        arrayBuffer(){return consume(this,'Response',data=>apply(byteBuffer,arrayBytes(data),[]));}
        bytes(){return consume(this,'Response',arrayBytes);}
        clone(){const s=stateOf(this);if(s.used)throw new TypeError('Body has already been consumed');const head=copyHeaders(s.headers,'response');hstate(head).immutable=hstate(s.headers).immutable;return make(s.data,s.meta,head,s.signal);}
        static error(){const head=new Headers();hstate(head).immutable=true;return make(null,{status:0,status_text:'',url:'',response_type:'error',redirected:false},head);}
        static json(data,init={}){const encoded=stringify(data);if(encoded===undefined)throw new TypeError('JSON serialization failed');const head=new Headers(init.headers);if(hstate(head).values['content-type']===undefined)change(head,'content-type','application/json',false);return new Response(encoded,{...init,headers:head});}
    }
    const requestState=value=>{const state=get(requests,value);if(!state)throw new TypeError('Illegal Request receiver');return state;};
    const requestOptions=(input,init)=>{
        const previous=get(requests,input),oldBody=previous?bodyState(input,'Request'):null;
        const url=previous?previous.url:op('resolve',usv(input));
        const method=op('method',`${init.method??previous?.method??'GET'}`),mode=`${init.mode??previous?.mode??'cors'}`,redirect=`${init.redirect??previous?.redirect??'follow'}`,credentials=`${init.credentials??previous?.credentials??'same-origin'}`;
        if(!['cors','same-origin','no-cors'].includes(mode)||!['follow','error','manual'].includes(redirect)||!['omit','same-origin','include'].includes(credentials)||mode==='no-cors'&&(redirect!=='follow'||!['GET','HEAD','POST'].includes(method)))throw new TypeError('Unsupported Request mode/redirect/credentials/method');
        for(const key of ['integrity','referrer','referrerPolicy','cache','keepalive','duplex'])if(init[key]!==undefined)throw new TypeError('Fetch option '+key+' is not implemented yet');
        const signal=depend(init.signal===undefined?previous?.signal??null:init.signal);
        const head=copyHeaders(init.headers??(previous?oldBody.headers:undefined),mode==='no-cors'?'request-no-cors':'request');
        const override=init.body!=null;
        if(!override&&oldBody?.used)throw new TypeError('Body has already been consumed');
        const extracted=override?extractBody(init.body):oldBody?{data:oldBody.data,type:null}:{data:null,type:null};
        if(extracted.data!==null&&['GET','HEAD'].includes(method))throw new TypeError('GET/HEAD cannot have a body');
        if(extracted.type!==null&&hstate(head).values['content-type']===undefined)change(head,'content-type',extracted.type,false);
        if(oldBody&&!override&&oldBody.data!==null)oldBody.used=true;
        return {meta:{url,method,mode,redirect,credentials,signal},body:{kind:'Request',data:extracted.data,used:false,headers:head,signal}};
    };
    class Request {
        constructor(input,init={}){if(!arguments.length)throw new TypeError('Request requires a URL');init??={};const s=requestOptions(input,init);put(requests,this,s.meta);put(bodies,this,s.body);}
        get url(){return requestState(this).url;}
        get method(){return requestState(this).method;}
        get mode(){return requestState(this).mode;}
        get redirect(){return requestState(this).redirect;}
        get credentials(){return requestState(this).credentials;}
        get signal(){return requestState(this).signal;}
        get headers(){requestState(this);return bodyState(this,'Request').headers;}
        get bodyUsed(){return bodyState(this,'Request').used;}
        get body(){return bodyStream(this,'Request');}
        get destination(){requestState(this);return '';}
        get cache(){requestState(this);return 'default';}
        get referrer(){requestState(this);return 'about:client';}
        get referrerPolicy(){requestState(this);return '';}
        get integrity(){requestState(this);return '';}
        get keepalive(){requestState(this);return false;}
        get duplex(){requestState(this);return 'half';}
        text(){return consume(this,'Request',decode);}
        json(){return consume(this,'Request',data=>parse(decode(data)));}
        arrayBuffer(){return consume(this,'Request',data=>apply(byteBuffer,arrayBytes(data),[]));}
        bytes(){return consume(this,'Request',arrayBytes);}
        clone(){const meta=requestState(this),s=bodyState(this,'Request');if(s.used)throw new TypeError('Body has already been consumed');const clone=create(Request.prototype),signal=depend(meta.signal);put(requests,clone,{...meta,signal});put(bodies,clone,{kind:'Request',data:s.data,used:false,headers:copyHeaders(s.headers,meta.mode==='no-cors'?'request-no-cors':'request'),signal});return clone;}
    }
    const encodeRequest=request=>{
        const meta=requestState(request),state=bodyState(request,'Request'),values=hstate(state.headers).values,names=keys(values);let head='[';
        for(let i=0;i<names.length;i++)head+=(i?',':'')+'['+stringify(names[i])+','+stringify(values[names[i]])+']';
        return '{"token":1,"url":'+stringify(meta.url)+',"method":'+stringify(meta.method)+',"mode":'+stringify(meta.mode)+',"redirect":'+stringify(meta.redirect)+',"credentials":'+stringify(meta.credentials)+',"headers":'+head+'],"body":'+(state.data===null?'null':encodeBytes(state.data))+'}';
    };
    function fetch(input,init={}){
        return new Promise((resolve,reject)=>{
            try{
                if(!arguments.length)throw new TypeError('fetch requires a URL');
                const request=new Request(input,init),meta=requestState(request),state=bodyState(request,'Request'),signal=meta.signal;
                if(signalState(signal).aborted){reject(signalState(signal).reason);return;}
                const encoded=encodeRequest(request);if(state.data!==null)state.used=true;
                const token=op('start',encoded),cancel=()=>{if(!mget(pending,token))return;mdel(pending,token);op('abort',String(token));reject(signalState(signal).reason);};
                const callbacks=signalState(signal).callbacks;callbacks[callbacks.length]=cancel;
                mset(pending,token,{resolve,reject,signal,cancel});
            }catch(error){reject(error);}
        });
    }
    for(const cls of [Headers,Request,Response,URL,URLSearchParams,AbortController,AbortSignal,Blob,File,ReadableStream,ReadableStreamDefaultReader,EventSource])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    Object.assign(globalThis,{Headers,Request,Response,URL,URLSearchParams,fetch,AbortController,AbortSignal,DOMException,Blob,File,ReadableStream,ReadableStreamDefaultReader,EventSource});
    return (kind,id,value)=>{
        if(kind!=='fetch')throw new TypeError('Unknown fetch control');const task=mget(pending,id);if(!task)return;mdel(pending,id);
        const state=signalState(task.signal),callbacks=dense();for(let i=0;i<state.callbacks.length;i++)if(state.callbacks[i]!==task.cancel)callbacks[callbacks.length]=state.callbacks[i];state.callbacks=callbacks;
        const reply=parse(value);if(reply.error!==null){task.reject(new TypeError('Failed to fetch'));return;}
        const meta=reply.response,head=new Headers(meta.headers);hstate(head).immutable=true;task.resolve(make(meta.body,meta,head,task.signal));
    };
})()
