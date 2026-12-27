// Web-facing wrappers. The tree, attributes, queries and mutations live in Rust.
(() => {
    'use strict';
    const Error=globalThis.Error,TypeError=globalThis.TypeError,String=globalThis.String,Map=globalThis.Map,WeakMap=globalThis.WeakMap,Function=globalThis.Function,Object=globalThis.Object,Reflect=globalThis.Reflect,Set=globalThis.Set;
    const flushScripts=globalThis.__rook_flush_scripts;
    delete globalThis.__rook_flush_scripts;
    const cookieNative=globalThis.__rook_cookie;delete globalThis.__rook_cookie;
    const native = globalThis.__rook_dom;
    const enqueueMicrotask=globalThis.__rook_queue_microtask;
    delete globalThis.__rook_queue_microtask;
    delete globalThis.__rook_dom;
    const exceptionSlots=new WeakMap(),exceptionGet=WeakMap.prototype.get,exceptionSet=WeakMap.prototype.set,exceptionApply=Reflect.apply;
    const exceptionState=receiver=>{const state=exceptionApply(exceptionGet,exceptionSlots,[receiver]);if(!state)throw new TypeError('Illegal DOMException receiver');return state;};
    const exceptionCodes=Object.freeze(Object.assign(Object.create(null),{IndexSizeError:1,HierarchyRequestError:3,WrongDocumentError:4,InvalidCharacterError:5,NoModificationAllowedError:7,NotFoundError:8,NotSupportedError:9,InUseAttributeError:10,InvalidStateError:11,SyntaxError:12,InvalidModificationError:13,NamespaceError:14,InvalidAccessError:15,TypeMismatchError:17,SecurityError:18,NetworkError:19,AbortError:20,URLMismatchError:21,QuotaExceededError:22,TimeoutError:23,InvalidNodeTypeError:24,DataCloneError:25}));
    class DOMException extends Error {
        constructor(message='',name='Error'){super();exceptionApply(exceptionSet,exceptionSlots,[this,{message:String(message),name:String(name)}]);}
        get name(){return exceptionState(this).name;}
        get message(){return exceptionState(this).message;}
        get code(){return exceptionCodes[exceptionState(this).name]??0;}
    }
    const exceptionConstants=['INDEX_SIZE_ERR','DOMSTRING_SIZE_ERR','HIERARCHY_REQUEST_ERR','WRONG_DOCUMENT_ERR','INVALID_CHARACTER_ERR','NO_DATA_ALLOWED_ERR','NO_MODIFICATION_ALLOWED_ERR','NOT_FOUND_ERR','NOT_SUPPORTED_ERR','INUSE_ATTRIBUTE_ERR','INVALID_STATE_ERR','SYNTAX_ERR','INVALID_MODIFICATION_ERR','NAMESPACE_ERR','INVALID_ACCESS_ERR','VALIDATION_ERR','TYPE_MISMATCH_ERR','SECURITY_ERR','NETWORK_ERR','ABORT_ERR','URL_MISMATCH_ERR','QUOTA_EXCEEDED_ERR','TIMEOUT_ERR','INVALID_NODE_TYPE_ERR','DATA_CLONE_ERR'];
    for(let index=0;index<exceptionConstants.length;index++)for(const target of [DOMException,DOMException.prototype])Object.defineProperty(target,exceptionConstants[index],{value:index+1,enumerable:true});
    Object.defineProperty(DOMException.prototype,Symbol.toStringTag,{value:'DOMException',configurable:true});
    let windowGlobal=globalThis,historyNavigation=null;
    const op = (name,id=0,a='',b='',state=undefined,hostCheck=undefined)=>{try{const result=native(name,id,a,b,state,hostCheck);if((name==='navigate'||name==='navigate_html'||name==='location_set')&&result?.same_document&&historyNavigation)historyNavigation(result);return result;}catch(error){if(name==='history_push'||name==='history_replace'||name==='history_go'||name==='history_length'||name==='history_restoration')throw error;const message=String(error.message);const at=message.indexOf(':');const kind=message.slice(0,at);if(['HierarchyRequestError','NoModificationAllowedError','NotFoundError','NotSupportedError','SyntaxError','InvalidCharacterError','NamespaceError','IndexSizeError','InvalidStateError','SecurityError','DataCloneError','QuotaExceededError'].includes(kind))throw new DOMException(message.slice(at+1).trim(),kind);throw error;}};
    const apply=Reflect.apply, define=Object.defineProperty, stringify=JSON.stringify,parse=JSON.parse;
    const originalWeakGet=WeakMap.prototype.get, originalWeakSet=WeakMap.prototype.set, originalWeakHas=WeakMap.prototype.has;
    const get=(map,key)=>apply(originalWeakGet,map,[key]), put=(map,key,value)=>apply(originalWeakSet,map,[key,value]), has=(map,key)=>apply(originalWeakHas,map,[key]);
    const originalMapGet=Map.prototype.get,originalMapSet=Map.prototype.set,originalMapHas=Map.prototype.has,originalMapDelete=Map.prototype.delete;
    const mget=(map,key)=>apply(originalMapGet,map,[key]),mset=(map,key,value)=>apply(originalMapSet,map,[key,value]),mhas=(map,key)=>apply(originalMapHas,map,[key]);
    const reportTaskError=error=>{let detail;try{detail=String(error);}catch{detail='exception (detail omitted)';}op('job_error',0,detail);};
    const queueMicrotask=callback=>{if(typeof callback!=='function')throw new TypeError('queueMicrotask requires a function');enqueueMicrotask(()=>{try{apply(callback,undefined,[]);}catch(error){reportTaskError(error);}});};
    const timers=new Map(), indirectEval=globalThis.eval;
    const schedule=(handler,delay,repeat,args)=>{
        delay=delay>>0;if(delay<0)delay=0;
        if(typeof handler!=='function'){const source=String(handler);handler=()=>apply(indirectEval,globalThis,[source]);}
        const id=op('timer_set',0,String(delay),String(repeat));mset(timers,id,{handler,args,repeat});return id;
    };
    const clear=value=>{const id=value>>0;if(id<1||id>4096)return;op('timer_clear',id);apply(originalMapDelete,timers,[id]);};
    const fireTimer=id=>{const timer=mget(timers,id);if(!timer)return;if(!timer.repeat)apply(originalMapDelete,timers,[id]);try{apply(timer.handler,globalThis,timer.args);}catch(error){reportTaskError(error);}};
    Object.assign(globalThis,{setTimeout:(handler,delay=0,...args)=>schedule(handler,delay,false,args),setInterval:(handler,delay=0,...args)=>schedule(handler,delay,true,args),clearTimeout:clear,clearInterval:clear,queueMicrotask});
    const frameCallbacks=new Map();
    const frameWindow=receiver=>{
        if(receiver!=null&&receiver!==windowGlobal)throw new TypeError('Illegal Window receiver');
    };
    const {requestAnimationFrame,cancelAnimationFrame}={
        requestAnimationFrame(callback){
            frameWindow(this);
            if(typeof callback!=='function')throw new TypeError('Animation frame callback must be a function');
            const id=op('animation_frame_request');
            mset(frameCallbacks,id,callback);
            return id;
        },
        cancelAnimationFrame(handle){
            frameWindow(this);
            if(!arguments.length)throw new TypeError('Animation frame handle is required');
            const id=handle>>>0;
            if(id<1||id>4096)return;
            op('animation_frame_cancel',id);
            apply(originalMapDelete,frameCallbacks,[id]);
        },
    };
    const fireAnimationFrame=(id,timestamp)=>{
        const callback=mget(frameCallbacks,id);
        if(!callback)return;
        apply(originalMapDelete,frameCallbacks,[id]);
        try{apply(callback,undefined,[+timestamp]);}catch(error){reportTaskError(error);}
    };
    Object.assign(globalThis,{requestAnimationFrame,cancelAnimationFrame});
    const secret = {}, ids = new WeakMap(), wrappers = new Map();
    const listeners = new WeakMap(), handlers = new WeakMap(), events = new WeakMap();
    const key = node => {
        if (!has(ids,node)) throw new TypeError('Illegal DOM receiver');
        return get(ids,node);
    };
    const info = node => op('info', key(node));
    // Private native-backed views; public wrappers never choose policy targets.
    const collectionSlots=new WeakMap(),liveCollections=new WeakMap(),CollectionProxy=globalThis.Proxy;
    const cCreate=Object.create,cSetProto=Reflect.setPrototypeOf,cGet=Reflect.get,cSet=Reflect.set,cHas=Reflect.has,cKeys=Reflect.ownKeys,cDescriptor=Object.getOwnPropertyDescriptor,cDefine=Reflect.defineProperty,cDelete=Reflect.deleteProperty,cProto=Reflect.getPrototypeOf;
    const cForEach=Array.prototype.forEach,cValues=Array.prototype.values,cKeysIterator=Array.prototype.keys,cEntries=Array.prototype.entries;
    const collectionState=(object,html)=>{const s=get(collectionSlots,object);if(!s||s.html!==html)throw new TypeError('Illegal collection receiver');return s;};
    const collectionCurrent=s=>{if(s.kind!==null){const version=op('collection_version');if(s.version!==version){const value=op('collection_read',s.id,s.kind,s.query);s.version=value.version;s.values=value.ids;s.names=[];s.namesVersion=null;}}return s.values;};
    const collectionNames=s=>{collectionCurrent(s);if(s.namesVersion!==s.version){const value=op('collection_read',s.id,s.namesKind,s.query);s.version=value.version;s.values=value.ids;s.names=value.names;s.namesVersion=value.version;}return s.names;};
    class NodeList {
        constructor(...args){if(args[0]!==secret)throw new TypeError('Illegal constructor');}
        get length(){return collectionCurrent(collectionState(this,false)).length;}
        item(index){const s=collectionState(this,false);if(!arguments.length)throw new TypeError('Index required');index=index>>>0;const values=collectionCurrent(s);return index<values.length?wrap(values[index]):null;}
    }
    class HTMLCollection {
        constructor(...args){if(args[0]!==secret)throw new TypeError('Illegal constructor');}
        get length(){return collectionCurrent(collectionState(this,true)).length;}
        item(index){const s=collectionState(this,true);if(!arguments.length)throw new TypeError('Index required');index=index>>>0;const values=collectionCurrent(s);return index<values.length?wrap(values[index]):null;}
        namedItem(name){const s=collectionState(this,true);if(!arguments.length)throw new TypeError('Name required');return collectionNamedFirst(s,`${name}`);}
    }
    for(const cls of [NodeList,HTMLCollection]){
        for(const name of ['length','item','namedItem']){const d=cDescriptor(cls.prototype,name);if(d)define(cls.prototype,name,{...d,enumerable:true});}
        define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
        define(cls.prototype,Symbol.iterator,{value:cValues,writable:true,configurable:true});
    }
    for(const [name,value] of [['forEach',cForEach],['values',cValues],['keys',cKeysIterator],['entries',cEntries]])define(NodeList.prototype,name,{value,writable:true,configurable:true,enumerable:true});
    const specializedState=(object,profile)=>{const s=get(collectionSlots,object);if(!s||s.profile!==profile)throw new TypeError('Illegal specialized collection receiver');return s;};
    const collectionNamedFirst=(s,name)=>{collectionNames(s);for(let i=0;i<s.names.length;i++)if(s.names[i][0]===name){const values=s.names[i][1];return values.length?wrap(values[0]):null;}return null;};
    const controlsNamed=(s,name)=>{collectionNames(s);for(let i=0;i<s.names.length;i++)if(s.names[i][0]===name){const values=s.names[i][1];if(values.length===1)return wrap(values[0]);if(values.length>1){if(!mhas(s.groups,name))mset(s.groups,name,collectionMake(s.id,'radio',[],false,'radio',name));return mget(s.groups,name);}}return null;};
    class RadioNodeList extends NodeList {
        get value(){const s=specializedState(this,'radio');return s.kind==='formNamedImages'?'':op('collection_radio_value',s.id,s.query);}
        set value(value){const s=specializedState(this,'radio');value=`${value}`;if(s.kind!=='formNamedImages')op('collection_radio_set',s.id,s.query,value);}
    }
    class HTMLFormControlsCollection extends HTMLCollection {
        namedItem(name){const s=specializedState(this,'controls');if(!arguments.length)throw new TypeError('Name required');return controlsNamed(s,`${name}`);}
    }
    class HTMLOptionsCollection extends HTMLCollection {
        get length(){return collectionCurrent(specializedState(this,'options')).length;}
        set length(value){const s=specializedState(this,'options');op('select_length',s.id,String(value>>>0));flushScripts();}
        get selectedIndex(){return op('selected_index',specializedState(this,'options').id);}
        set selectedIndex(value){op('set_selected_index',specializedState(this,'options').id,String(value>>0));}
        add(element,before=null){const s=specializedState(this,'options');if(!arguments.length)throw new TypeError('Option required');addOption(s.id,element,before);}
        remove(index){const s=specializedState(this,'options');if(!arguments.length)throw new TypeError('Index required');op('select_remove',s.id,String(index>>0));}
    }
    const optionNode=(node,group=false)=>{const id=key(node),i=op('info',id);if(i.namespace!=='http://www.w3.org/1999/xhtml'||(i.local!=='option'&&(!group||i.local!=='optgroup')))throw new TypeError('Illegal option argument');return id;};
    const selectId=node=>{const id=key(node),i=op('info',id);if(i.namespace!=='http://www.w3.org/1999/xhtml'||i.local!=='select')throw new TypeError('Illegal select receiver');return id;};
    const addOption=(id,element,before)=>{const node=optionNode(element,true);let reference='';if(before!==null&&before!==undefined){if(has(ids,before)&&op('info',key(before)).namespace==='http://www.w3.org/1999/xhtml'&&op('info',key(before)).type===1)reference='n:'+key(before);else reference='i:'+(before>>0);}op('select_add',id,String(node),reference);flushScripts();};
    const setOptionIndex=(id,index,value)=>{const node=value===null||value===undefined?'':String(optionNode(value));op('select_index',id,String(index),node);flushScripts();};
    for(const cls of [RadioNodeList,HTMLFormControlsCollection,HTMLOptionsCollection]){
        const names=Object.getOwnPropertyNames(cls.prototype);for(let i=0;i<names.length;i++)if(names[i]!=='constructor')define(cls.prototype,names[i],{...cDescriptor(cls.prototype,names[i]),enumerable:true});
        define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    }
    const collectionIndex=p=>typeof p==='string'&&p!==''&&(p>>>0)!==4294967295&&String(p>>>0)===p;
    const collectionMake=(id,kind,values,html,profile='',query='')=>{
        op('collection_create',0,String(values.length),query);
        const namesKind=kind==='controls'?'namedControls':kind==='forms'?'namedForms':kind==='options'?'namedOptions':kind==='selectedOptions'?'namedSelectedOptions':kind==='tag'||kind==='tagNS'||kind==='class'?kind:'namedChildren';const s={__proto__:null,id,kind,values,html,profile,query,namesKind,groups:profile==='controls'?new Map():null,version:null,names:[],namesVersion:null},target=cCreate((profile==='controls'?HTMLFormControlsCollection:profile==='options'?HTMLOptionsCollection:profile==='radio'?RadioNodeList:html?HTMLCollection:NodeList).prototype);
        const named=(p,visible)=>{if(!html||typeof p!=='string'||p==='')return null;if(visible&&(cDescriptor(target,p)||(cProto(target)!==null&&cHas(cProto(target),p))))return null;if(profile==='controls')return controlsNamed(s,p);return collectionNamedFirst(s,p);};
        const proxy=new CollectionProxy(target,{
            get(t,p,receiver){const values=collectionCurrent(s);if(collectionIndex(p))return (p>>>0)<values.length?wrap(values[p>>>0]):undefined;const n=named(p,true);return n===null?cGet(t,p,receiver):n;},
            has(t,p){const values=collectionCurrent(s);return collectionIndex(p)?(p>>>0)<values.length:named(p,true)!==null||cHas(t,p);},
            ownKeys(t){const values=collectionCurrent(s),out=[],seen=new Set();const add=p=>{if(!apply(originalSetHas,seen,[p])){apply(originalSetAdd,seen,[p]);define(out,String(out.length),{value:p,writable:true,enumerable:true,configurable:true});}};for(let i=0;i<values.length;i++)add(String(i));if(html)collectionNames(s);if(html)for(let i=0;i<s.names.length;i++)add(s.names[i][0]);const own=cKeys(t);for(let i=0;i<own.length;i++)add(own[i]);return out;},
            getOwnPropertyDescriptor(t,p){const values=collectionCurrent(s);if(collectionIndex(p))return (p>>>0)<values.length?{value:wrap(values[p>>>0]),writable:profile==='options',enumerable:true,configurable:true}:undefined;const own=cDescriptor(t,p);if(own)return own;const n=named(p,true);return n===null?undefined:{value:n,writable:false,enumerable:profile==='options'||profile==='controls',configurable:true};},
            set(t,p,value,receiver){if(profile==='options'&&collectionIndex(p)){setOptionIndex(id,p>>>0,value);return true;}if(collectionIndex(p)||named(p,true)!==null)return false;return cSet(t,p,value,receiver);},
            defineProperty(t,p,d){if(profile==='options'&&collectionIndex(p)){if(d.configurable===false||!cDescriptor(d,'value'))return false;setOptionIndex(id,p>>>0,d.value);return true;}if(collectionIndex(p)||named(p,true)!==null)return false;return cDefine(t,p,d);},
            deleteProperty(t,p){const values=collectionCurrent(s);if(collectionIndex(p)&&(p>>>0)<values.length||named(p,true)!==null)return false;return cDelete(t,p);},
            preventExtensions(){return false;}
        });put(collectionSlots,proxy,s);return proxy;
    };
    const originalSetHas=Set.prototype.has,originalSetAdd=Set.prototype.add;
    const parentKey=node=>{const id=key(node),type=op('info',id).type;if(type!==1&&type!==9&&type!==11)throw new TypeError('Illegal ParentNode receiver');return id;};
    const staticNodeList=values=>collectionMake(0,null,values,false);
    const liveCollection=(node,kind,html=false,profile='')=>{const id=key(node);let cache=get(liveCollections,node);if(!cache)put(liveCollections,node,cache={__proto__:null});if(!cache[kind])cache[kind]=collectionMake(id,kind,[],html,profile);return cache[kind];};
    const eventState=receiver=>{const data=get(events,receiver);if(!data)throw new TypeError('Illegal Event receiver');return data;};
    const appendEventItem = (list, value) => define(list, list.length, {
        __proto__: null, value, writable: true, enumerable: true, configurable: true
    });
    const mutationObserverSlots=new WeakMap(),mutationRecordSlots=new WeakMap(),mutationOwners=new Map();
    const mutationSlot=(slots,value)=>{
        const state=get(slots,value);
        if(!state)throw new TypeError('Illegal mutation observer receiver');
        return state;
    };
    class MutationRecord {
        constructor(token,data){
            if(token!==secret)throw new TypeError('Illegal constructor');
            put(mutationRecordSlots,this,{__proto__:null,data,added:null,removed:null});
        }
        get type(){return mutationSlot(mutationRecordSlots,this).data.type;}
        get target(){return wrap(mutationSlot(mutationRecordSlots,this).data.target);}
        get addedNodes(){
            const state=mutationSlot(mutationRecordSlots,this);
            return state.added??=staticNodeList(state.data.addedNodes);
        }
        get removedNodes(){
            const state=mutationSlot(mutationRecordSlots,this);
            return state.removed??=staticNodeList(state.data.removedNodes);
        }
        get previousSibling(){return wrap(mutationSlot(mutationRecordSlots,this).data.previousSibling);}
        get nextSibling(){return wrap(mutationSlot(mutationRecordSlots,this).data.nextSibling);}
        get attributeName(){return mutationSlot(mutationRecordSlots,this).data.attributeName;}
        get attributeNamespace(){return mutationSlot(mutationRecordSlots,this).data.attributeNamespace;}
        get oldValue(){return mutationSlot(mutationRecordSlots,this).data.oldValue;}
    }
    const takeMutations=(state,delivery)=>{
        const raw=op(delivery?'mutation_deliver':'mutation_take',state.id),records=[];
        for(let index=0;index<raw.length;index++)appendEventItem(records,new MutationRecord(secret,raw[index]));
        return records;
    };
    const deliverMutations=()=>{
        const pending=op('mutation_begin');
        for(let index=0;index<pending.length;index++){
            const observer=mget(mutationOwners,pending[index]);
            if(!observer)continue;
            const state=mutationSlot(mutationObserverSlots,observer),records=takeMutations(state,true);
            if(records.length){
                try{apply(state.callback,observer,[records,observer]);}
                catch(error){reportTaskError(error);}
            }
        }
    };
    class MutationObserver {
        constructor(callback){
            if(typeof callback!=='function')throw new TypeError('MutationObserver requires a callback');
            put(mutationObserverSlots,this,{__proto__:null,id:op('mutation_create'),callback});
        }
        observe(target,...args){
            const state=mutationSlot(mutationObserverSlots,this),id=key(target);
            const options=args[0]??{__proto__:null};
            if(typeof options!=='object'&&typeof options!=='function')throw new TypeError('Expected a MutationObserverInit dictionary');
            const filter=options.attributeFilter;
            let attributeFilter=null;
            if(filter!==undefined){
                if(filter===null||typeof filter!=='object'&&typeof filter!=='function')throw new TypeError('Expected an attributeFilter sequence');
                attributeFilter=[];
                define(attributeFilter,'toJSON',{__proto__:null,value:undefined});
                for(const name of filter){
                    if(attributeFilter.length===64)throw new DOMException('MutationObserver attribute filter limit exceeded','QuotaExceededError');
                    appendEventItem(attributeFilter,`${name}`);
                }
            }
            const attributeOldValue=options.attributeOldValue,attributesOption=options.attributes;
            const characterDataOption=options.characterData,characterDataOldValue=options.characterDataOldValue;
            const childList=!!options.childList,subtree=!!options.subtree;
            const attributes=attributesOption===undefined?(attributeOldValue!==undefined||attributeFilter!==null):!!attributesOption;
            const characterData=characterDataOption===undefined?characterDataOldValue!==undefined:!!characterDataOption;
            if(!(childList||attributes||characterData)||!attributes&&(!!attributeOldValue||attributeFilter!==null)||!characterData&&!!characterDataOldValue)
                throw new TypeError('Invalid mutation observer options');
            op('mutation_observe',id,String(state.id),stringify({__proto__:null,childList,attributes,characterData,subtree,
                attributeFilter,attributeOldValue:!!attributeOldValue,characterDataOldValue:!!characterDataOldValue}),deliverMutations);
            mset(mutationOwners,state.id,this);
        }
        disconnect(){
            const state=mutationSlot(mutationObserverSlots,this);
            op('mutation_disconnect',state.id);
            apply(originalMapDelete,mutationOwners,[state.id]);
        }
        takeRecords(){return takeMutations(mutationSlot(mutationObserverSlots,this),false);}
    }
    for(const cls of [MutationObserver,MutationRecord]){
        for(const name of Object.getOwnPropertyNames(cls.prototype)){
            if(name!=='constructor')define(cls.prototype,name,{...cDescriptor(cls.prototype,name),enumerable:true});
        }
        define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    }
    Object.assign(globalThis,{MutationObserver,MutationRecord});
    const invocationTarget = (data, item) => item.node === null ? data.nonNodeTarget : wrap(item.node);
    function visibleEventPath(data) {
        const {path, pathIndex: current} = data;
        if (current < 0) return [];
        let hidden = 0;
        for (let i = path.length - 1; ; i--) {
            if (path[i].closed_root) hidden++;
            if (i === current) break;
            if (path[i].closed_slot) hidden--;
        }

        const before = [];
        let level = hidden, maxLevel = hidden;
        for (let i = current - 1; i >= 0; i--) {
            const item = path[i];
            if (item.closed_root) level++;
            if (level <= maxLevel) appendEventItem(before, invocationTarget(data, item));
            if (item.closed_slot) {
                level--;
                if (level < maxLevel) maxLevel = level;
            }
        }
        const result = [];
        for (let i = before.length - 1; i >= 0; i--) appendEventItem(result, before[i]);
        appendEventItem(result, invocationTarget(data, path[current]));

        level = maxLevel = hidden;
        for (let i = current + 1; i < path.length; i++) {
            const item = path[i];
            if (item.closed_slot) level++;
            if (level <= maxLevel) appendEventItem(result, invocationTarget(data, item));
            if (item.closed_root) {
                level--;
                if (level < maxLevel) maxLevel = level;
            }
        }
        return result;
    }
    const trustedDispatch = Symbol();
    class Event {
        constructor(type, options = {}) {
            if(!arguments.length)throw new TypeError('Event type is required');options??={};
            put(events,this, {__proto__:null,type: String(type), bubbles:!!options.bubbles, cancelable:!!options.cancelable,
                composed:!!options.composed,target:null,currentTarget:null,phase:0,path:[],pathIndex:-1,
                nonNodeTarget:null,preparedPath:null,passive:false,
                prevented:false,stop:false,immediate:false,dispatching:false,trusted:false});
            define(this,'isTrusted',{get(){return eventState(this).trusted;}});
        }
        get type(){return eventState(this).type;}
        get bubbles(){return eventState(this).bubbles;}
        get cancelable(){return eventState(this).cancelable;}
        get composed(){return eventState(this).composed;}
        get target(){return eventState(this).target;}
        get currentTarget(){return eventState(this).currentTarget;}
        get eventPhase(){return eventState(this).phase;}
        get defaultPrevented(){return eventState(this).prevented;}
        get cancelBubble(){return eventState(this).stop;}
        set cancelBubble(value){if(value)eventState(this).stop=true;}
        get returnValue(){return !eventState(this).prevented;}
        set returnValue(value){if(!value)apply(preventDefault,this,[]);}
        composedPath(){return visibleEventPath(eventState(this));}
        preventDefault(){const data=eventState(this);if(data.cancelable&&!data.passive)data.prevented=true;}
        stopPropagation(){eventState(this).stop=true;}
        stopImmediatePropagation(){eventState(this).stop=eventState(this).immediate=true;}
    }
    const preventDefault=Event.prototype.preventDefault;
    for(const [name,value] of [['NONE',0],['CAPTURING_PHASE',1],['AT_TARGET',2],['BUBBLING_PHASE',3]])for(const cls of [Event,Event.prototype])define(cls,name,{value,enumerable:true});
    const customEventDetails = new WeakMap();
    class CustomEvent extends Event {
        constructor(type, options = {}) {
            if (!arguments.length) throw new TypeError('Event type is required');
            options ??= {};
            super(type, options);
            const detail = options.detail;
            put(customEventDetails, this, detail === undefined ? null : detail);
        }
        get detail() {
            if (!has(customEventDetails, this)) throw new TypeError('Illegal CustomEvent receiver');
            return get(customEventDetails, this);
        }
    }
    define(CustomEvent.prototype, Symbol.toStringTag, {value: 'CustomEvent', configurable: true});
    const uiEvents=new WeakMap(),focusEvents=new WeakMap(),keyEvents=new WeakMap(),inputEvents=new WeakMap();
    const slot=(map,receiver)=>{const data=get(map,receiver);if(!data)throw new TypeError('Illegal UI event receiver');return data;};
    class UIEvent extends Event {
        constructor(type,options={}){if(!arguments.length)throw new TypeError('Event type is required');options??={};super(type,options);const view=options.view??null;if(view!==null&&view!==globalThis)throw new TypeError('UIEvent view must be this Window or null');put(uiEvents,this,{view,detail:options.detail>>0});}
        get view(){return slot(uiEvents,this).view;}
        get detail(){return slot(uiEvents,this).detail;}
    }
    class FocusEvent extends UIEvent {
        constructor(type,options={}){if(!arguments.length)throw new TypeError('Event type is required');options??={};super(type,options);const related=options.relatedTarget??null;if(related!==null&&!has(targets,related))throw new TypeError('Invalid relatedTarget');put(focusEvents,this,{relatedTarget:related});}
        get relatedTarget(){return slot(focusEvents,this).relatedTarget;}
    }
    const mouseEvents=new WeakMap(),finiteNumber=globalThis.Number.isFinite;
    class MouseEvent extends UIEvent {
        constructor(type,options={}){
            if(!arguments.length)throw new TypeError('Event type is required');options??={};super(type,options);
            const related=options.relatedTarget??null;if(related!==null&&!has(targets,related))throw new TypeError('Invalid relatedTarget');
            const data={button:((+options.button||0)<<16)>>16,buttons:(options.buttons>>>0)&65535,relatedTarget:related,ctrlKey:!!options.ctrlKey,shiftKey:!!options.shiftKey,altKey:!!options.altKey,metaKey:!!options.metaKey};
            for(const name of ['screenX','screenY','clientX','clientY']){const v=+(options[name]??0);if(!finiteNumber(v))throw new TypeError('MouseEvent coordinates must be finite');data[name]=v;}
            data.offsetX=data.clientX;data.offsetY=data.clientY;put(mouseEvents,this,data);
        }
        get x(){return slot(mouseEvents,this).clientX;}
        get y(){return slot(mouseEvents,this).clientY;}
        get which(){return slot(mouseEvents,this).button+1;}
        get button(){const v=slot(mouseEvents,this).button;return v===-1?0:v;}
        get pageX(){const d=slot(mouseEvents,this);return d.clientX+(slot(uiEvents,this).view===globalThis?op('scroll_position').left:0);}
        get pageY(){const d=slot(mouseEvents,this);return d.clientY+(slot(uiEvents,this).view===globalThis?op('scroll_position').top:0);}
        get offsetX(){return mouseOffset(this,'X');}
        get offsetY(){return mouseOffset(this,'Y');}
        getModifierState(key){const d=slot(mouseEvents,this);switch(String(key)){case 'Control':return d.ctrlKey;case 'Shift':return d.shiftKey;case 'Alt':return d.altKey;case 'Meta':return d.metaKey;default:return false;}}
    }
    const mouseOffset=(event,axis)=>{const d=slot(mouseEvents,event),s=eventState(event),v=d['client'+axis];if(d.nativeOffsets)return d['offset'+axis];const target=s.target;if(has(ids,target)&&op('info',key(target)).type===1){const rect=op('geometry_bounds',key(target));return v-rect[axis==='X'?'x':'y'];}return v;};
    for(const name of ['screenX','screenY','clientX','clientY','buttons','relatedTarget','ctrlKey','shiftKey','altKey','metaKey'])define(MouseEvent.prototype,name,{configurable:true,enumerable:true,get(){return slot(mouseEvents,this)[name];}});
    define(MouseEvent.prototype,Symbol.toStringTag,{value:'MouseEvent',configurable:true});
    class KeyboardEvent extends UIEvent {
        constructor(type,options={}){if(!arguments.length)throw new TypeError('Event type is required');options??={};super(type,options);put(keyEvents,this,{key:String(options.key??''),code:String(options.code??''),location:options.location>>>0,repeat:!!options.repeat,isComposing:!!options.isComposing,ctrlKey:!!options.ctrlKey,shiftKey:!!options.shiftKey,altKey:!!options.altKey,metaKey:!!options.metaKey,keyCode:options.keyCode>>>0,charCode:options.charCode>>>0,altGraph:!!options.modifierAltGraph,capsLock:!!options.modifierCapsLock,numLock:!!options.modifierNumLock,scrollLock:!!options.modifierScrollLock,fn:!!options.modifierFn,fnLock:!!options.modifierFnLock,hyper:!!options.modifierHyper,super:!!options.modifierSuper,symbol:!!options.modifierSymbol,symbolLock:!!options.modifierSymbolLock});}
        getModifierState(key){const name=String(key),data=slot(keyEvents,this);return !!data[({Alt:'altKey',AltGraph:'altGraph',CapsLock:'capsLock',Control:'ctrlKey',Fn:'fn',FnLock:'fnLock',Hyper:'hyper',Meta:'metaKey',NumLock:'numLock',ScrollLock:'scrollLock',Shift:'shiftKey',Super:'super',Symbol:'symbol',SymbolLock:'symbolLock'})[name]];}
        get which(){return slot(keyEvents,this).keyCode;}
    }
    for(const name of ['key','code','location','repeat','isComposing','ctrlKey','shiftKey','altKey','metaKey','keyCode','charCode'])define(KeyboardEvent.prototype,name,{configurable:true,enumerable:true,get(){return slot(keyEvents,this)[name];}});
    for(const [name,value] of [['DOM_KEY_LOCATION_STANDARD',0],['DOM_KEY_LOCATION_LEFT',1],['DOM_KEY_LOCATION_RIGHT',2],['DOM_KEY_LOCATION_NUMPAD',3]])for(const cls of [KeyboardEvent,KeyboardEvent.prototype])define(cls,name,{value,enumerable:true});
    class InputEvent extends UIEvent {
        constructor(type,options={}){if(!arguments.length)throw new TypeError('Event type is required');options??={};super(type,options);if(options.dataTransfer!=null||options.targetRanges?.length)throw new DOMException('DataTransfer/StaticRange are not implemented','NotSupportedError');put(inputEvents,this,{data:options.data==null?null:String(options.data),inputType:String(options.inputType??''),isComposing:!!options.isComposing});}
        get data(){return slot(inputEvents,this).data;}
        get inputType(){return slot(inputEvents,this).inputType;}
        get isComposing(){return slot(inputEvents,this).isComposing;}
        get dataTransfer(){slot(inputEvents,this);return null;}
        getTargetRanges(){slot(inputEvents,this);return [];}
    }
    const targets=new WeakMap();put(targets,globalThis,true);
    const targetState=target=>{if(!has(targets,target))throw new TypeError('Illegal EventTarget receiver');};
    const removeListener=(target,type,callback,capture)=>{
        const table = get(listeners,target);
        if (!table) return;
        const entries = mget(table,type) ?? [];
        const live = [];
        for (let i = 0; i < entries.length; i++) {
            const entry = entries[i];
            if (entry.callback === callback && entry.capture === capture) entry.removed = true;
            if (!entry.removed) appendEventItem(live, entry);
        }
        mset(table, type, live);
    };
    class EventTarget {
        constructor(){put(targets,this,true);}
        addEventListener(type, callback, options = {}) {
            targetState(this);type=String(type);
            if (callback==null) return;
            if(typeof callback!=='function'&&typeof callback!=='object')throw new TypeError('Invalid event listener');
            const capture=typeof options==='boolean'?options:!!options?.capture;
            if(options?.signal!==undefined)throw new Error('AbortSignal event listener option is not implemented');
            const once=!!options?.once, passive=!!options?.passive;
            let table=get(listeners,this);if(!table)put(listeners,this,table=new Map());
            let entries=mget(table,type);if(!entries)mset(table,type,entries=[]);
            for (let i=0; i<entries.length; i++) {
                const entry=entries[i];
                if (entry.callback===callback && entry.capture===capture) return;
            }
            appendEventItem(entries,{__proto__:null,callback,capture,once,passive,removed:false});
        }
        removeEventListener(type, callback,options={}){targetState(this);removeListener(this,String(type),callback,typeof options==='boolean'?options:!!options?.capture);}
        dispatchEvent(event, nativeToken=undefined){
            targetState(this);
            const data=get(events,event);
            if(!data||data.dispatching)throw new TypeError('Invalid or already-dispatched event');
            data.trusted=nativeToken===trustedDispatch;
            const relatedState=get(focusEvents,event)??get(mouseEvents,event);
            const related=relatedState?.relatedTarget??null;
            const relatedId=related!==null&&has(ids,related)?key(related):null;
            data.dispatching=true;data.stop=data.immediate=false;
            let clearTargets=false;
            try {
                // Native ancestry is frozen before page callbacks can reparent nodes.
                const isNode=has(ids,this);
                data.nonNodeTarget=isNode?windowGlobal:this;
                if (isNode) {
                    const plan=data.preparedPath??
                        op('event_path',key(this),data.composed?'composed':'local',relatedId===null?'':`${relatedId}`);
                    data.preparedPath=null;
                    if (plan===null) return !data.prevented;
                    data.path=plan.items;
                    clearTargets=plan.clear_targets;
                    const end=data.path[data.path.length-1];
                    if (end.node===0 && data.type!=='load') {
                        appendEventItem(data.path,{
                            __proto__:null,node:null,target:end.target,related:end.related,at_target:false,
                            closed_root:false,closed_slot:false
                        });
                    }
                } else {
                    const adjusted=relatedId===null?null:op('event_outer_target',relatedId);
                    data.path=[{
                        __proto__:null,node:null,target:null,related:adjusted,at_target:true,
                        closed_root:false,closed_slot:false
                    }];
                }
                const invoke=(index,capture,phase)=>{
                    const item=data.path[index];
                    data.target=item.target===null?this:wrap(item.target);
                    if (relatedState) relatedState.relatedTarget=relatedId===null?related:wrap(item.related);
                    if(data.stop)return;
                    const current=invocationTarget(data,item);
                    data.currentTarget=current;data.phase=phase;data.pathIndex=index;
                    const table=get(listeners,current);
                    const entries=table?mget(table,data.type):null;
                    const snapshot=[];
                    for (let i=0;entries && i<entries.length;i++) appendEventItem(snapshot,entries[i]);
                    for(let i=0;i<snapshot.length;i++){
                        const entry=snapshot[i];
                        if(entry.removed||entry.capture!==capture)continue;
                        if(entry.once)removeListener(current,data.type,entry.callback,capture);
                        data.passive=entry.passive;
                        try{if(typeof entry.callback==='function')apply(entry.callback,current,[event]);else entry.callback.handleEvent(event);}catch(error){reportTaskError(error);}
                        data.passive=false;
                        if(data.immediate)break;
                    }
                    if(!capture)try{const handler=getHandler(current,data.type);if(!data.immediate&&typeof handler==='function'&&apply(handler,current,[event])===false)apply(preventDefault,event,[]);}catch(error){reportTaskError(error);}
                };
                for(let i=data.path.length-1;i>=0;i--)invoke(i,true,data.path[i].at_target?2:1);
                for(let i=0;i<data.path.length;i++){
                    if(data.path[i].at_target)invoke(i,false,2);
                    else if(data.bubbles)invoke(i,false,3);
                }
            } finally {
                data.currentTarget=null;data.phase=0;data.path=[];data.pathIndex=-1;data.nonNodeTarget=null;
                data.dispatching=false;data.stop=data.immediate=data.passive=false;
                if(clearTargets){
                    data.target=null;
                    if(relatedState)relatedState.relatedTarget=null;
                }
            }
            return !data.prevented;
        }
    }
    const performanceReceiver=receiver=>{
        if(receiver!==performance)throw new TypeError('Illegal Performance receiver');
    };
    class Performance extends EventTarget {
        constructor(token){
            if(token!==secret)throw new TypeError('Illegal constructor');
            super();
        }
        now(){performanceReceiver(this);return op('clock_now');}
        get timeOrigin(){performanceReceiver(this);return op('clock_origin');}
        toJSON(){performanceReceiver(this);return {timeOrigin:op('clock_origin')};}
    }
    define(Performance.prototype,Symbol.toStringTag,{value:'Performance',configurable:true});
    const performance=new Performance(secret);
    Object.assign(globalThis,{Performance,performance});
    class Node extends EventTarget {
        constructor(token,id){super();if(token!==secret)throw new TypeError('Illegal constructor');put(ids,this,id);mset(wrappers,id,this);}
        get nodeType(){return info(this).type;}
        get nodeName(){return info(this).name;}
        get parentNode(){return wrap(info(this).parent);}
        get parentElement(){const p=this.parentNode;return p?.nodeType===1?p:null;}
        get childNodes(){return liveCollection(this,'childNodes');}
        get children(){parentKey(this);return liveCollection(this,'children',true);}
        get firstChild(){const nodes=info(this).children;return nodes.length?wrap(nodes[0]):null;}
        get firstElementChild(){const nodes=op('collection_read',parentKey(this),'elementIds').ids;return nodes.length?wrap(nodes[0]):null;}
        get lastChild(){const nodes=info(this).children;return nodes.length?wrap(nodes[nodes.length-1]):null;}
        get nextSibling(){const parent=info(this).parent;if(parent===null)return null;const children=op('info',parent).children,id=key(this);for(let i=0;i<children.length;i++)if(children[i]===id)return i+1<children.length?wrap(children[i+1]):null;return null;}
        get previousSibling(){const parent=info(this).parent;if(parent===null)return null;const children=op('info',parent).children,id=key(this);for(let i=0;i<children.length;i++)if(children[i]===id)return i>0?wrap(children[i-1]):null;return null;}
        lookupNamespaceURI(prefix){if(!arguments.length)throw new TypeError('lookupNamespaceURI requires an argument');return op('lookup_ns',key(this),prefix==null?'':`${prefix}`);}
        lookupPrefix(namespace){if(!arguments.length)throw new TypeError('lookupPrefix requires an argument');return op('lookup_prefix',key(this),namespace==null?'':`${namespace}`);}
        isDefaultNamespace(namespace){if(!arguments.length)throw new TypeError('isDefaultNamespace requires an argument');return op('lookup_ns',key(this),'')===(namespace==null||namespace===''?null:`${namespace}`);}
        get baseURI(){return op('node_base_uri',key(this));}
        get ownerDocument(){const state=info(this);return state.type===9?null:wrap(state.owner);}
        get isConnected(){return info(this).connected;}
        getRootNode(options = undefined) {
            const id = key(this);
            if (options != null && typeof options !== 'object' && typeof options !== 'function') {
                throw new TypeError('Invalid GetRootNodeOptions');
            }
            return wrap(op('root_node', id, options?.composed ? 'composed' : 'local'));
        }
        get textContent(){const id=key(this),type=op('info',id).type;return type===9||type===10?null:op('text',id);}
        set textContent(value){const id=key(this);value=value==null?'':`${value}`;const type=op('info',id).type;if(type!==9&&type!==10){op('set_text',id,value);flushScripts();}}
        get nodeValue(){return [3,7,8].includes(this.nodeType)?this.textContent:null;}
        set nodeValue(value){if([3,7,8].includes(this.nodeType))this.textContent=value;}
        cloneNode(subtree=false){return wrap(op('clone_node',key(this),subtree?'deep':'shallow'));}
        insertBefore(child,before){if(arguments.length<2)throw new TypeError('insertBefore requires two arguments');op('insert_before',key(this),String(key(child)),before==null?'':String(key(before)));flushScripts();return child;}
        appendChild(child){op('append',key(this),String(key(child)));flushScripts();return child;}
        replaceChild(node,child){if(arguments.length<2)throw new TypeError('replaceChild requires two arguments');op('replace_child',key(this),String(key(node)),String(key(child)));flushScripts();return child;}
        removeChild(child){op('remove_child',key(this),String(key(child)));return child;}
        contains(node){while(node){if(node===this)return true;node=node.parentNode;}return false;}
        querySelector(selector){const id=parentKey(this);if(!arguments.length)throw new TypeError('Selector required');const value=op('query_first',id,`${selector}`);return value===null?null:wrap(value);}
        querySelectorAll(selector){const id=parentKey(this);if(!arguments.length)throw new TypeError('Selector required');return staticNodeList(op('query',id,`${selector}`));}
    }
    for(const name of ['cloneNode','getRootNode'])define(Node.prototype,name,{...cDescriptor(Node.prototype,name),enumerable:true});
    for(const [name,value] of [['ELEMENT_NODE',1],['ATTRIBUTE_NODE',2],['TEXT_NODE',3],['CDATA_SECTION_NODE',4],['ENTITY_REFERENCE_NODE',5],['ENTITY_NODE',6],['PROCESSING_INSTRUCTION_NODE',7],['COMMENT_NODE',8],['DOCUMENT_NODE',9],['DOCUMENT_TYPE_NODE',10],['DOCUMENT_FRAGMENT_NODE',11],['NOTATION_NODE',12]])for(const target of [Node,Node.prototype])define(target,name,{value,enumerable:true});
    const characterKey=node=>{const id=key(node),type=op('info',id).type;if(type!==3&&type!==7&&type!==8)throw new TypeError('Illegal CharacterData receiver');return id;};
    class CharacterData extends Node {
        get data(){return op('text',characterKey(this));}
        set data(value){op('set_text',characterKey(this),`${value}`);flushScripts();}
        get length(){return op('text',characterKey(this)).length;}
    }
    class Text extends CharacterData {
        constructor(data=''){return constructNode(op('create_text',0,`${data}`),new.target);}
        get assignedSlot(){const id=characterKey(this);if(op('info',id).type!==3)throw new TypeError('Illegal Text receiver');return wrap(op('assigned_slot',id));}
    }
    class ProcessingInstruction extends CharacterData {
        constructor(target,data=""){if(arguments.length<1)throw new TypeError('One argument required');target=`${target}`;data=`${data}`;return constructNode(op('create_pi',0,target,data),new.target);}
        get target(){const id=characterKey(this),s=op('info',id);if(s.type!==7)throw new TypeError('Illegal ProcessingInstruction receiver');return s.name;}
    }
    class Comment extends CharacterData {
        constructor(data=''){return constructNode(op('create_comment',0,`${data}`),new.target);}
    }
    define(Text.prototype,'assignedSlot',{...cDescriptor(Text.prototype,'assignedSlot'),enumerable:true});
    for(const cls of [CharacterData,Text,Comment,ProcessingInstruction])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    const doctypeKey=receiver=>{const id=key(receiver);if(op('info',id).type!==10)throw new TypeError('Illegal DocumentType receiver');return id;};
    class DocumentType extends Node {
        get name(){return op('doctype_data',doctypeKey(this)).name;}
        get publicId(){return op('doctype_data',doctypeKey(this)).publicId;}
        get systemId(){return op('doctype_data',doctypeKey(this)).systemId;}
    }
    define(DocumentType.prototype,Symbol.toStringTag,{value:'DocumentType',configurable:true});
    const documentKey=node=>{const id=key(node);if(op('info',id).type!==9)throw new TypeError('Illegal Document receiver');return id;};
    const implementationSlots=new WeakMap(),implementations=new Map();
    class DOMImplementation {
        constructor(){throw new TypeError('Illegal constructor');}
        createDocumentType(name,publicId,systemId){if(!has(implementationSlots,this))throw new TypeError('Illegal DOMImplementation receiver');if(arguments.length<3)throw new TypeError('Three arguments required');name=`${name}`;publicId=`${publicId}`;systemId=`${systemId}`;return wrap(op('create_doctype',get(implementationSlots,this),name,'['+stringify(publicId)+','+stringify(systemId)+']'));}
    }
    define(DOMImplementation.prototype,Symbol.toStringTag,{value:'DOMImplementation',configurable:true});
    for(const name of ['name','publicId','systemId'])define(DocumentType.prototype,name,{...cDescriptor(DocumentType.prototype,name),enumerable:true});
    define(DOMImplementation.prototype,'createDocumentType',{...cDescriptor(DOMImplementation.prototype,'createDocumentType'),enumerable:true});
    const implementationFor=id=>{if(mhas(implementations,id))return mget(implementations,id);const value=cCreate(DOMImplementation.prototype);put(implementationSlots,value,id);mset(implementations,id,value);return value;};
    const implementation=implementationFor(0);
    class DocumentFragment extends Node {
        constructor(){return constructNode(op('create_fragment'),new.target);}
        getElementById(value) {
            const id = key(this);
            if (op('info', id).type !== 11) throw new TypeError('Illegal DocumentFragment receiver');
            if (!arguments.length) throw new TypeError('ID required');
            return wrap(op('find_id', id, `${value}`));
        }
    }
    const shadowInfo = node => {
        const state = info(node);
        if (!state.shadow) throw new TypeError('Illegal ShadowRoot receiver');
        return state.shadow;
    };
    class ShadowRoot extends DocumentFragment {
        constructor() { throw new TypeError('Illegal constructor'); }
        get host() { return wrap(shadowInfo(this).host); }
        get mode() { return shadowInfo(this).mode; }
        get activeElement() { shadowInfo(this); return wrap(op('shadow_active_element', key(this))); }
        get innerHTML() { shadowInfo(this); return op('inner_html', key(this)); }
        set innerHTML(value) {
            shadowInfo(this);
            op('set_inner_html', key(this), value === null ? '' : String(value));
            flushScripts();
        }
    }
    define(ShadowRoot.prototype, Symbol.toStringTag, {value: 'ShadowRoot', configurable: true});
    for (const name of ['host','mode','activeElement','innerHTML']) {
        define(ShadowRoot.prototype, name, {...cDescriptor(ShadowRoot.prototype, name), enumerable: true});
    }
    define(DocumentFragment.prototype, 'getElementById',
        {...cDescriptor(DocumentFragment.prototype, 'getElementById'), enumerable: true});
    const elementInfo=node=>{const state=info(node);if(state.type!==1)throw new TypeError('Illegal Element receiver');return state;};
    class Element extends Node {
        get namespaceURI(){return elementInfo(this).namespace;}
        get prefix(){return elementInfo(this).prefix;}
        get localName(){return elementInfo(this).local;}

        matches(selector){
            elementInfo(this);
            if(!arguments.length)throw new TypeError('Selector required');
            return op('selector_matches',key(this),`${selector}`);
        }
        closest(selector){
            elementInfo(this);
            if(!arguments.length)throw new TypeError('Selector required');
            return wrap(op('selector_closest',key(this),`${selector}`));
        }

        get assignedSlot() {
            elementInfo(this);
            return wrap(op('assigned_slot', key(this)));
        }
        get shadowRoot() {
            elementInfo(this);
            return wrap(op('shadow_root', key(this)));
        }
        attachShadow(init) {
            elementInfo(this);
            const id = key(this);
            if (init == null || typeof init !== 'object' && typeof init !== 'function') {
                throw new TypeError('ShadowRootInit with mode is required');
            }
            const clonable = !!init.clonable;
            const registry = init.customElementRegistry;
            const delegatesFocus = !!init.delegatesFocus;
            const rawMode = init.mode;
            if (rawMode === undefined) throw new TypeError('Shadow root mode is required');
            const mode = `${rawMode}`;
            if (mode !== 'open' && mode !== 'closed') throw new TypeError('Invalid shadow root mode');
            const serializable = !!init.serializable;
            const rawAssignment = init.slotAssignment;
            const assignment = rawAssignment === undefined ? 'named' : `${rawAssignment}`;
            if (assignment !== 'named' && assignment !== 'manual') throw new TypeError('Invalid slot assignment');
            if (clonable || registry != null || delegatesFocus || serializable || assignment === 'manual') {
                throw new DOMException('Requested shadow root options are unavailable', 'NotSupportedError');
            }
            return wrap(op('attach_shadow', id, mode));
        }

        get innerHTML(){return op('inner_html',key(this));}
        set innerHTML(value){op('set_inner_html',key(this),value===null?'':String(value));flushScripts();}
        get outerHTML(){return op('outer_html',key(this));}
        set outerHTML(value){op('set_outer_html',key(this),value===null?'':String(value));flushScripts();}
        insertAdjacentHTML(position,html){if(arguments.length<2)throw new TypeError('insertAdjacentHTML requires two arguments');op('adjacent_html',key(this),String(position),String(html));flushScripts();}
        get tagName(){return elementInfo(this).name;}
        getAttributeNames(){elementInfo(this);return op('attr_names',key(this));}
        getAttributeNS(namespace,local){if(arguments.length<2)throw new TypeError('getAttributeNS requires two arguments');elementInfo(this);return op('attr_ns',key(this),namespace==null?'':`${namespace}`,`${local}`);}
        hasAttributeNS(namespace,local){if(arguments.length<2)throw new TypeError('hasAttributeNS requires two arguments');elementInfo(this);return op('attr_ns',key(this),namespace==null?'':`${namespace}`,`${local}`)!==null;}
        setAttributeNS(namespace,name,value){if(arguments.length<3)throw new TypeError('setAttributeNS requires three arguments');elementInfo(this);const uri=namespace==null?'':`${namespace}`,qname=`${name}`,text=`${value}`;op('set_attr_ns',key(this),uri,'['+stringify(qname)+','+stringify(text)+']');flushScripts();}
        removeAttributeNS(namespace,local){if(arguments.length<2)throw new TypeError('removeAttributeNS requires two arguments');elementInfo(this);op('remove_attr_ns',key(this),namespace==null?'':`${namespace}`,`${local}`);}
        getAttribute(name){elementInfo(this);return op('attr',key(this),`${name}`);}
        setAttribute(name,value){elementInfo(this);op('set_attr',key(this),`${name}`,`${value}`);flushScripts();}
        hasAttribute(name){return this.getAttribute(name)!==null;}
        removeAttribute(name){elementInfo(this);op('remove_attr',key(this),`${name}`);}
        get id(){return op('idl_attr',key(this),'id')??'';}set id(v){op('set_idl_attr',key(this),'id',`${v}`);}
        get className(){return op('idl_attr',key(this),'class')??'';}set className(v){op('set_idl_attr',key(this),'class',`${v}`);}
        get type(){return op('idl_attr',key(this),'type')??(op('info',key(this)).local==='input'?'text':'');} set type(v){op('set_idl_attr',key(this),'type',String(v));flushScripts();}
        get value(){return op('value',key(this));} set value(v){op('set_value',key(this),String(v));}
        get integrity(){return op('idl_attr',key(this),'integrity')??'';}set integrity(v){op('set_idl_attr',key(this),'integrity',String(v));flushScripts();}
        get crossOrigin(){return op('idl_attr',key(this),'crossorigin');}set crossOrigin(v){op('set_idl_attr',key(this),'crossorigin',String(v));flushScripts();}
        get defer(){return op('idl_attr',key(this),'defer')!==null;}set defer(v){v?op('set_idl_attr',key(this),'defer',''):op('remove_idl_attr',key(this),'defer');flushScripts();}
        get noModule(){return op('idl_attr',key(this),'nomodule')!==null;}set noModule(v){v?op('set_idl_attr',key(this),'nomodule',''):op('remove_idl_attr',key(this),'nomodule');flushScripts();}
        get src(){const src=op('idl_attr',key(this),'src');return src===null?'':op('resolve',key(this),src);}set src(v){op('set_idl_attr',key(this),'src',String(v));flushScripts();}
        get text(){return op('text',key(this));}set text(v){op('set_text',key(this),String(v));flushScripts();}
        get async(){return op('script_async',key(this));}set async(v){op('set_script_async',key(this),String(!!v));flushScripts();}
        get rel(){return op('idl_attr',key(this),'rel')??'';}set rel(value){op('set_idl_attr',key(this),'rel',`${value}`);}
        get media(){return op('idl_attr',key(this),'media')??'';}set media(value){op('set_idl_attr',key(this),'media',`${value}`);}
        get href(){const href=op('idl_attr',key(this),'href');return href===null?'':op('resolve',key(this),href);}set href(v){op('set_idl_attr',key(this),'href',`${v}`);}
        get disabled(){return op('idl_attr',key(this),'disabled')!==null;}set disabled(v){v?op('set_idl_attr',key(this),'disabled',''):op('remove_idl_attr',key(this),'disabled');}
        get hidden(){return op('idl_attr',key(this),'hidden')!==null;}set hidden(v){v?op('set_idl_attr',key(this),'hidden',''):op('remove_idl_attr',key(this),'hidden');}
        get classList(){const element=this;const tokens=()=>(op('idl_attr',key(element),'class')??'').split(/\s+/).filter(Boolean);const valid=t=>{t=String(t);if(!t||/\s/.test(t))throw new Error('Invalid class token');return t;};return {
            contains(token){return tokens().includes(valid(token));},
            add(...values){op('set_idl_attr',key(element),'class',[...new Set([...tokens(),...values.map(valid)])].join(' '));},
            remove(...values){values=values.map(valid);op('set_idl_attr',key(element),'class',tokens().filter(t=>!values.includes(t)).join(' '));},
            toggle(token,force){token=valid(token);const present=tokens().includes(token);const add=force===undefined?!present:!!force;add?this.add(token):this.remove(token);return add;},
            toString(){return tokens().join(' ');}
        };}
        click(){activate(this);}

    }
    const rectSlots=new WeakMap(),rectLists=new WeakMap();
    const rectState=rect=>{const s=get(rectSlots,rect);if(!s)throw new TypeError('Illegal DOMRect receiver');return s;};
    const rectInit=other=>{if(other==null)other={};if(typeof other!=='object'&&typeof other!=='function')throw new TypeError('DOMRectInit requires a dictionary');const height=+(other.height??0),width=+(other.width??0),x=+(other.x??0),y=+(other.y??0);return [x,y,width,height];};
    class DOMRectReadOnly {
        constructor(x=0,y=0,width=0,height=0){put(rectSlots,this,{x:+x,y:+y,width:+width,height:+height});}
        static fromRect(other={}){return new DOMRectReadOnly(...rectInit(other));}
        get x(){return rectState(this).x;}get y(){return rectState(this).y;}
        get width(){return rectState(this).width;}get height(){return rectState(this).height;}
        get top(){const s=rectState(this);return s.y+(s.height<0?s.height:0);}
        get right(){const s=rectState(this);return s.x+(s.width<0?0:s.width);}
        get bottom(){const s=rectState(this);return s.y+(s.height<0?0:s.height);}
        get left(){const s=rectState(this);return s.x+(s.width<0?s.width:0);}
        toJSON(){const s=rectState(this);return {x:s.x,y:s.y,width:s.width,height:s.height,top:s.y+(s.height<0?s.height:0),right:s.x+(s.width<0?0:s.width),bottom:s.y+(s.height<0?0:s.height),left:s.x+(s.width<0?s.width:0)};}
    }
    class DOMRect extends DOMRectReadOnly {
        static fromRect(other={}){return new DOMRect(...rectInit(other));}
    }
    for(const n of ['x','y','width','height'])define(DOMRect.prototype,n,{enumerable:true,configurable:true,get(){return rectState(this)[n];},set(v){const s=rectState(this);s[n]=+v;}});
    class DOMRectList {
        constructor(token,values){if(token!==secret)throw new TypeError('Illegal constructor');put(rectLists,this,values);for(let i=0;i<values.length;i++)define(this,String(i),{enumerable:true,value:values[i]});}
        get length(){const s=get(rectLists,this);if(!s)throw new TypeError('Illegal DOMRectList receiver');return s.length;}
        item(index){const s=get(rectLists,this);if(!s)throw new TypeError('Illegal DOMRectList receiver');if(!arguments.length)throw new TypeError('Index required');return s[index>>>0]??null;}
        *[Symbol.iterator](){const s=get(rectLists,this);if(!s)throw new TypeError('Illegal DOMRectList receiver');for(let i=0;i<s.length;i++)yield s[i];}
    }
    for(const cls of [DOMRectReadOnly,DOMRect,DOMRectList]){for(const n of Object.getOwnPropertyNames(cls.prototype)){if(n!=='constructor')define(cls.prototype,n,{...Object.getOwnPropertyDescriptor(cls.prototype,n),enumerable:true});}if(cls.fromRect&&Object.hasOwn(cls,'fromRect'))define(cls,'fromRect',{...Object.getOwnPropertyDescriptor(cls,'fromRect'),enumerable:true});}
    const rectFromNative=s=>new DOMRect(s.x,s.y,s.width,s.height);
    const intersectionSlots=new WeakMap(), intersectionEntrySlots=new WeakMap(), intersectionOwners=new Map();
    const freezeThresholds=Object.freeze, finiteThreshold=Number.isFinite, thresholdIterator=Symbol.iterator;
    const readOnlyRect=value=>value===null?null:new DOMRectReadOnly(value.x,value.y,value.width,value.height);
    const intersectionState=observer=>{
        const state=get(intersectionSlots,observer);
        if(!state)throw new TypeError('Illegal IntersectionObserver receiver');
        return state;
    };
    const intersectionThresholds=threshold=>{
        if(threshold===undefined)return '';
        let serialized='',count=0;
        const add=value=>{
            const n=+value;
            if(!finiteThreshold(n))throw new TypeError('Threshold must be a finite number');
            if(n<0||n>1)throw new RangeError('Threshold must be between zero and one');
            if(++count>32)throw new RangeError('Too many intersection thresholds');
            serialized+=n+' ';
        };
        if(threshold!=null&&(typeof threshold==='object'||typeof threshold==='function')&&threshold[thresholdIterator]!=null){
            for(const value of threshold)add(value);
        }else add(threshold);
        return serialized;
    };
    class IntersectionObserverEntry {
        constructor(token,record){
            if(token!==secret)throw new TypeError('Illegal constructor');
            put(intersectionEntrySlots,this,{
                target:wrap(record.target),
                time:record.time,
                rootBounds:readOnlyRect(record.root_bounds),
                boundingClientRect:readOnlyRect(record.bounding_client_rect),
                intersectionRect:readOnlyRect(record.intersection_rect),
                intersectionRatio:record.intersection_ratio,
                isIntersecting:record.is_intersecting,
            });
        }
    }
    for(const field of ['target','time','rootBounds','boundingClientRect','intersectionRect','intersectionRatio','isIntersecting']){
        define(IntersectionObserverEntry.prototype,field,{enumerable:true,configurable:true,get(){
            const state=get(intersectionEntrySlots,this);
            if(!state)throw new TypeError('Illegal IntersectionObserverEntry receiver');
            return state[field];
        }});
    }
    const takeIntersectionEntries=id=>{
        const {entries,active}=op('intersection_take',id);
        if(!active)apply(originalMapDelete,intersectionOwners,[id]);
        const records=[];
        for(let i=0;i<entries.length;i++)records[i]=new IntersectionObserverEntry(secret,entries[i]);
        return records;
    };
    class IntersectionObserver {
        constructor(callback,options={}){
            if(typeof callback!=='function')throw new TypeError('Intersection observer callback must be a function');
            options??={};
            if(typeof options!=='object'&&typeof options!=='function')throw new TypeError('IntersectionObserverInit requires a dictionary');
            if(options.trackVisibility||+(options.delay??0)>0)throw new DOMException('Intersection visibility tracking and delays are not implemented','NotSupportedError');
            const root=options.root??null;
            const rootId=root===null?0:key(root);
            if(root!==null){
                const type=op('info',rootId).type;
                if(type!==1&&type!==9)throw new TypeError('IntersectionObserver root must be an Element or Document');
            }
            const rootMargin=options.rootMargin,scrollMargin=options.scrollMargin;
            const config=op('intersection_create',rootId,stringify({
                __proto__:null,
                rootMargin:rootMargin===undefined?'0px':cssString(rootMargin),
                scrollMargin:scrollMargin===undefined?'0px':cssString(scrollMargin),
                thresholds:intersectionThresholds(options.threshold),
            }));
            put(intersectionSlots,this,{
                id:config.id,callback,root,rootMargin:config.rootMargin,
                scrollMargin:config.scrollMargin,thresholds:freezeThresholds(config.thresholds),
            });
        }
        get root(){return intersectionState(this).root;}
        get rootMargin(){return intersectionState(this).rootMargin;}
        get scrollMargin(){return intersectionState(this).scrollMargin;}
        get thresholds(){return intersectionState(this).thresholds;}
        observe(target){
            const state=intersectionState(this);
            elementInfo(target);
            op('intersection_observe',state.id,String(key(target)));
            mset(intersectionOwners,state.id,this);
        }
        unobserve(target){
            const state=intersectionState(this);
            elementInfo(target);
            if(!op('intersection_unobserve',state.id,String(key(target))))apply(originalMapDelete,intersectionOwners,[state.id]);
        }
        disconnect(){
            const state=intersectionState(this);
            if(!op('intersection_disconnect',state.id))apply(originalMapDelete,intersectionOwners,[state.id]);
        }
        takeRecords(){return takeIntersectionEntries(intersectionState(this).id);}
    }
    const deliverIntersection=id=>{
        const observer=mget(intersectionOwners,id);
        const entries=takeIntersectionEntries(id);
        if(observer&&entries.length){
            try{apply(intersectionState(observer).callback,observer,[entries,observer]);}
            catch(error){reportTaskError(error);}
        }
    };
    for(const cls of [IntersectionObserver,IntersectionObserverEntry])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    Object.assign(globalThis,{IntersectionObserver,IntersectionObserverEntry});
    const scrollOptions=args=>{
        if(args.length>=2)return [String(+args[0]),String(+args[1])];
        const o=args[0];if(o!==null&&o!==undefined&&typeof o!=='object'&&typeof o!=='function')throw new TypeError('Scroll options must be a dictionary');
        const rawBehavior=o?.behavior;const behavior=rawBehavior===undefined?'auto':cssString(rawBehavior);if(!['auto','instant','smooth'].includes(behavior))throw new TypeError('Invalid scroll behavior');if(behavior==='smooth')throw new DOMException('Smooth scrolling is not implemented','NotSupportedError');
        const left=o?.left,top=o?.top;return [left===undefined?'':String(+left),top===undefined?'':String(+top)];
    };
    const ScrollPromise=globalThis.Promise,deleteScrollMap=Map.prototype.delete,scrollPromises=new Map();let scrollPromiseCount=0,scrollPending=0;
    const scrollCall=(receiver,args,relative,element)=>new ScrollPromise((resolve,reject)=>{try{
        const id=element?(elementInfo(receiver),key(receiver)):0;
        if(!element&&receiver!==globalThis&&receiver!==undefined&&receiver!==null)throw new TypeError('Illegal Window receiver');
        if(scrollPromiseCount>=4096||scrollPending>=128)throw new RangeError('Scroll promise budget exceeded');scrollPromiseCount++;
        const [x,y]=scrollOptions(args),state=op(relative?'scroll_by':'scroll_to',id,x,y);
        if(!state.changed){resolve({__proto__:null,interrupted:false});return;}
        mset(scrollPromises,state.target,{__proto__:null,resolve,next:mget(scrollPromises,state.target)});scrollPending++;
    }catch(error){reject(error);}});
    const finishScroll=id=>{let p=mget(scrollPromises,id);apply(deleteScrollMap,scrollPromises,[id]);while(p){scrollPending--;p.resolve({__proto__:null,interrupted:false});p=p.next;}};
    for(const name of ['scroll','scrollTo','scrollBy'])define(Element.prototype,name,{enumerable:true,configurable:true,writable:true,value:function(...args){return scrollCall(this,args,name==='scrollBy',true);}});
    for(const [name,field] of [['scrollTop','top'],['scrollLeft','left']])define(Element.prototype,name,{enumerable:true,configurable:true,get(){elementInfo(this);return op('scroll_info',key(this))[field];},set(value){elementInfo(this);const n=String(+value);op('scroll_to',key(this),field==='left'?n:'',field==='top'?n:'');}});
    for(const [name,field] of [['scrollWidth','width'],['scrollHeight','height'],['clientWidth','client_width'],['clientHeight','client_height']])define(Element.prototype,name,{enumerable:true,configurable:true,get(){elementInfo(this);return op('scroll_info',key(this))[field];}});
    for(const [name,field] of [['clientTop','client_top'],['clientLeft','client_left']])define(Element.prototype,name,{enumerable:true,configurable:true,get(){elementInfo(this);return op('scroll_info',key(this))[field];}});
    define(Element.prototype,'getBoundingClientRect',{configurable:true,writable:true,value:function(){elementInfo(this);return rectFromNative(op('geometry_bounds',key(this)));}});
    define(Element.prototype,'getClientRects',{configurable:true,writable:true,value:function(){elementInfo(this);return new DOMRectList(secret,op('geometry_rects',key(this)).map(rectFromNative));}});
    for(const cls of [DOMRect,DOMRectReadOnly,DOMRectList])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    for (const name of ['shadowRoot','attachShadow','assignedSlot','matches','closest']) {
        define(Element.prototype, name, {...cDescriptor(Element.prototype, name), enumerable: true});
    }
    class HTMLElement extends Element {
        focus(){focusElement(this);}
        blur(){const id=key(this);if(op('focused')===id)focusElement(null);}
        get tabIndex(){return op('tab_index',key(this));}
        set tabIndex(value){op('set_idl_attr',key(this),'tabindex',String(value>>0));}
    }
    for(const name of ['type','value','integrity','crossOrigin','defer','noModule','src','text','async','href','disabled','hidden','click']){
        define(HTMLElement.prototype,name,Object.getOwnPropertyDescriptor(Element.prototype,name));delete Element.prototype[name];
    }

    const NativeImagePromise=globalThis.Promise,imageDecodes=new WeakMap();let imageDecodeCount=0;
    const imageId=node=>{const id=key(node),s=op('info',id);if(s.namespace!=='http://www.w3.org/1999/xhtml'||s.local!=='img')throw new TypeError('Illegal HTMLImageElement receiver');return id;};
    const imageDecodeError=()=>new DOMException('Image cannot be decoded','EncodingError');
    const settleImage=node=>{const id=imageId(node),state=op('image_info',id);let p=get(imageDecodes,node),kept=null;while(p){const next=p.next;if(p.version!==state.version||state.complete){if(p.version===state.version&&state.decoded)p.resolve();else p.reject(imageDecodeError());}else{p.next=kept;kept=p;}p=next;}put(imageDecodes,node,kept);};
    class HTMLImageElement extends HTMLElement {
        get complete(){return op('image_info',imageId(this)).complete;}
        get naturalWidth(){return op('image_info',imageId(this)).naturalWidth;}
        get naturalHeight(){return op('image_info',imageId(this)).naturalHeight;}
        get currentSrc(){return op('image_info',imageId(this)).currentSrc;}
        get width(){return op('image_width',imageId(this));}set width(v){const n=+v;op('set_idl_attr',imageId(this),'width',String(n>>>0));}
        get height(){return op('image_height',imageId(this));}set height(v){const n=+v;op('set_idl_attr',imageId(this),'height',String(n>>>0));}
        get alt(){return op('idl_attr',imageId(this),'alt')??'';}set alt(v){op('set_idl_attr',imageId(this),'alt',String(v));}
        decode(){const node=this,id=imageId(node),state=op('image_info',id);return new NativeImagePromise((resolve,reject)=>{if(++imageDecodeCount>128){reject(new DOMException('Image decode promise limit exceeded','QuotaExceededError'));return;}if(state.complete){state.decoded?resolve():reject(imageDecodeError());return;}put(imageDecodes,node,{resolve,reject,version:state.version,next:get(imageDecodes,node)??null});});}
    }
    for(const name of ['src','crossOrigin']){const d=Object.getOwnPropertyDescriptor(HTMLElement.prototype,name);define(HTMLImageElement.prototype,name,{configurable:true,enumerable:true,get(){imageId(this);return apply(d.get,this,[]);},set(v){imageId(this);apply(d.set,this,[v]);}});}
    for(const name of Object.getOwnPropertyNames(HTMLImageElement.prototype))if(name!=='constructor')define(HTMLImageElement.prototype,name,{...Object.getOwnPropertyDescriptor(HTMLImageElement.prototype,name),enumerable:true});
    define(HTMLImageElement.prototype,Symbol.toStringTag,{value:'HTMLImageElement',configurable:true});
    function Image(width,height){if(!new.target)throw new TypeError('Image requires new');const node=wrap(op('create',0,'img')),id=imageId(node);if(arguments.length>0)op('set_idl_attr',id,'width',String((+width)>>>0));if(arguments.length>1)op('set_idl_attr',id,'height',String((+height)>>>0));return node;}
    Image.prototype=HTMLImageElement.prototype;
    // Private wrappers carry no font authority. All context state and work quotas
    // live in Rust. Measurement allocates no pixel buffer; drawing is not exposed.
    const canvasContexts=new WeakMap(),contextCanvases=new WeakMap(),metricSlots=new WeakMap();
    const canvasId=node=>{const id=key(node),s=op('info',id);if(s.namespace!=='http://www.w3.org/1999/xhtml'||s.local!=='canvas')throw new TypeError('Illegal HTMLCanvasElement receiver');return id;};
    const contextId=context=>{const node=get(contextCanvases,context);if(!node)throw new TypeError('Illegal CanvasRenderingContext2D receiver');return canvasId(node);};
    class TextMetrics {
        constructor(token,values){if(token!==secret)throw new TypeError('Illegal constructor');put(metricSlots,this,values);}
    }
    for(const name of ['width','actualBoundingBoxLeft','actualBoundingBoxRight','actualBoundingBoxAscent','actualBoundingBoxDescent','fontBoundingBoxAscent','fontBoundingBoxDescent'])define(TextMetrics.prototype,name,{enumerable:true,configurable:true,get(){const s=get(metricSlots,this);if(!s)throw new TypeError('Illegal TextMetrics receiver');return s[name];}});
    class CanvasRenderingContext2D {
        constructor(token,canvas){if(token!==secret)throw new TypeError('Illegal constructor');put(contextCanvases,this,canvas);}
        get canvas(){contextId(this);return get(contextCanvases,this);}
        get font(){return op('canvas_state',contextId(this)).font;}
        set font(value){const id=contextId(this);op('canvas_font',id,`${value}`);}
        measureText(text){const id=contextId(this);if(!arguments.length)throw new TypeError('Text is required');return new TextMetrics(secret,op('canvas_measure',id,`${text}`));}
        save(){op('canvas_save',contextId(this));}
        restore(){op('canvas_restore',contextId(this));}
        reset(){op('canvas_reset',contextId(this));}
    }
    for(const name of ['direction','textAlign','fontKerning','textBaseline'])define(CanvasRenderingContext2D.prototype,name,{enumerable:true,configurable:true,get(){return op('canvas_state',contextId(this))[name];},set(value){const id=contextId(this);op('canvas_property',id,name,`${value}`);}});
    class HTMLCanvasElement extends HTMLElement {
        getContext(type){const id=canvasId(this);if(!arguments.length)throw new TypeError('Context type required');if(!op('canvas_context',id,`${type}`))return null;let context=get(canvasContexts,this);if(!context){context=new CanvasRenderingContext2D(secret,this);put(canvasContexts,this,context);}return context;}
        get width(){return op('canvas_dimension',canvasId(this),'width');}
        set width(value){op('set_idl_attr',canvasId(this),'width',`${value>>>0}`);}
        get height(){return op('canvas_dimension',canvasId(this),'height');}
        set height(value){op('set_idl_attr',canvasId(this),'height',`${value>>>0}`);}
    }
    for(const cls of [HTMLCanvasElement,CanvasRenderingContext2D,TextMetrics])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    const charsetReceiver=(node,tag)=>{const id=key(node),state=op('info',id);if(state.namespace!=='http://www.w3.org/1999/xhtml'||state.local!==tag)throw new TypeError('Illegal charset receiver');return id;};
    class HTMLLinkElement extends HTMLElement {
        get charset(){return op('idl_attr',charsetReceiver(this,'link'),'charset')??'';}
        set charset(value){const id=charsetReceiver(this,'link');value=`${value}`;op('set_idl_attr',id,'charset',value);}
    }
    class HTMLScriptElement extends HTMLElement {
        get charset(){return op('idl_attr',charsetReceiver(this,'script'),'charset')??'';}
        set charset(value){const id=charsetReceiver(this,'script');value=`${value}`;op('set_idl_attr',id,'charset',value);}

        static supports(type){if(!arguments.length)throw new TypeError('Script type required');type=`${type}`;return type==='classic'||type==='module'||type==='importmap';}
    }
    for(const cls of [HTMLScriptElement,HTMLLinkElement])define(cls.prototype,'charset',{...Object.getOwnPropertyDescriptor(cls.prototype,'charset'),enumerable:true});
    const controlId=node=>{const id=key(node),state=op('info',id);if(state.namespace!=='http://www.w3.org/1999/xhtml'||state.local!=='input'&&state.local!=='textarea')throw new TypeError('Illegal text control receiver');return id;};
    const controlSelection=node=>{const id=controlId(node),selection=op('selection',id);if(selection===null)throw new DOMException('Selection does not apply to this control','InvalidStateError');return [id,selection];};
    const selectionTasks=new Map();
    const selectionChanged=(id,select=false)=>{
        // Coalesce selectionchange like the platform algorithm; select gets a
        // distinct task for each explicit range change.
        if(select)schedule(()=>apply(dispatch,wrap(id),[new Event('select',{__proto__:null,bubbles:true}),trustedDispatch]),0,false,[]);
        if(mhas(selectionTasks,id))return;mset(selectionTasks,id,true);
        schedule(()=>{apply(originalMapDelete,selectionTasks,[id]);apply(dispatch,wrap(id),[new Event('selectionchange',{__proto__:null,bubbles:true}),trustedDispatch]);},0,false,[]);
    };
    const selectRange=(node,start,end,direction='none')=>{const id=controlId(node);start=start>>>0;end=end>>>0;direction=String(direction);if(direction!=='forward'&&direction!=='backward')direction='none';if(op('selection_set',id,'{"start":'+start+',"end":'+end+',"direction":'+stringify(direction)+'}'))selectionChanged(id,true);};
    class HTMLInputElement extends HTMLElement {
        get indeterminate(){return op('indeterminate',key(this));}set indeterminate(value){op('set_indeterminate',key(this),value?'true':'false');}
        get selectionStart(){const value=op('selection',controlId(this));return value===null?null:value.start;}
        set selectionStart(value){const start=value>>>0,[,s]=controlSelection(this);selectRange(this,start,start>s.end?start:s.end,s.direction);}
        get selectionEnd(){const value=op('selection',controlId(this));return value===null?null:value.end;}
        set selectionEnd(value){const end=value>>>0,[,s]=controlSelection(this);selectRange(this,s.start,end,s.direction);}
        get selectionDirection(){const value=op('selection',controlId(this));return value===null?null:value.direction;}
        set selectionDirection(value){const direction=String(value),[,s]=controlSelection(this);selectRange(this,s.start,s.end,direction);}
        setSelectionRange(start,end,direction){if(arguments.length<2)throw new TypeError('setSelectionRange requires two arguments');selectRange(this,start,end,direction);}
        select(){const id=controlId(this);if(op('selection',id)!==null)selectRange(this,0,4294967295);}
        setRangeText(replacement,start,end,mode='preserve'){
            if(arguments.length===0||arguments.length===2)throw new TypeError('setRangeText requires one or at least three arguments');
            replacement=String(replacement);if(arguments.length>1){start=start>>>0;end=end>>>0;mode=String(mode);if(mode!=='select'&&mode!=='start'&&mode!=='end'&&mode!=='preserve')throw new TypeError('Invalid selection mode');}
            const [id,s]=controlSelection(this);if(arguments.length===1){start=s.start;end=s.end;}
            if(op('range_text',id,replacement,'{"start":'+start+',"end":'+end+',"mode":'+stringify(mode)+'}'))selectionChanged(id,true);
        }
        get defaultValue(){return op('idl_attr',controlId(this),'value')??'';}
        set defaultValue(value){op('set_idl_attr',controlId(this),'value',String(value));}
        get readOnly(){return op('idl_attr',controlId(this),'readonly')!==null;}
        set readOnly(value){value?op('set_idl_attr',controlId(this),'readonly',''):op('remove_idl_attr',controlId(this),'readonly');}
    }
    class HTMLTextAreaElement extends HTMLElement {
        get defaultValue(){return op('text',controlId(this));}
        set defaultValue(value){op('set_text',controlId(this),String(value));}
    }
    for(const name of ['selectionStart','selectionEnd','selectionDirection','setSelectionRange','setRangeText','select','readOnly'])define(HTMLTextAreaElement.prototype,name,Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,name));
    // Capture native value getters/setters before page overrides. Value is the
    // only DOM string transported directly as UTF-16 instead of UTF-8 JSON.
    const valueDescriptor=Object.getOwnPropertyDescriptor(HTMLElement.prototype,'value');
    for(const cls of [HTMLInputElement,HTMLTextAreaElement])define(cls.prototype,'value',{configurable:true,enumerable:true,get(){controlId(this);return apply(valueDescriptor.get,this,[]);},set(value){const id=controlId(this),before=op('selection',id);apply(valueDescriptor.set,this,[value===null?'':value]);const after=op('selection',id);if(before&&after&&(before.start!==after.start||before.end!==after.end||before.direction!==after.direction))selectionChanged(id);}});
    // Original bounded scalar FormData and form interfaces. Native Rust owns
    // association, current values, selection/checked state and navigation policy.
    const formSlots=new WeakMap(),formDataSlots=new WeakMap(),submissionEncodingSlots=new WeakMap(),submitSlots=new WeakMap(),formDataEventSlots=new WeakMap();
    const formId=node=>{const id=key(node),s=op('info',id);if(s.namespace!=='http://www.w3.org/1999/xhtml'||s.local!=='form')throw new TypeError('Illegal HTMLFormElement receiver');return id;};
    const formState=form=>{let s=get(formSlots,form);if(!s)put(formSlots,form,s={firing:false,constructing:false,resetting:false});return s;};
    const dataState=data=>{const s=get(formDataSlots,data);if(!s)throw new TypeError('Illegal FormData receiver');return s;};
    const originalCharCodeAt=String.prototype.charCodeAt;
    const scalar=value=>{const s=String(value);let out='';for(let i=0;i<s.length;i++){const c=apply(originalCharCodeAt,s,[i]);if(c>=0xd800&&c<=0xdbff){const d=apply(originalCharCodeAt,s,[i+1]);if(d>=0xdc00&&d<=0xdfff){out+=s[i]+s[++i];continue;}out+='\ufffd';}else out+=c>=0xdc00&&c<=0xdfff?'\ufffd':s[i];}return out;};
    const encodeEntries=data=>{const entries=dataState(data);let out='[';for(let i=0;i<entries.length;i++){const e=entries[i];out+=(i?',':'')+'['+stringify(e[0])+','+stringify(e[1])+']';}return out+']';};
    const checkData=entries=>{let length=0;for(let i=0;i<entries.length;i++)length+=entries[i][0].length+entries[i][1].length;if(entries.length>1024||length>65536)throw new DOMException('FormData scalar limit exceeded','QuotaExceededError');};
    function constructData(form,submitter,submission=false){
        const id=formId(form),state=formState(form);op('form_submitter',id,submitter===null?'null':String(key(submitter)));
        if(state.constructing)throw new DOMException('Form entry list construction is active','InvalidStateError');
        state.constructing=true;
        try{const data=new FormData(),selected=op(submission?'form_submission_entries':'form_entries',id,submitter===null?'null':String(key(submitter)));put(formDataSlots,data,submission?selected.entries:selected);if(submission)put(submissionEncodingSlots,data,selected.encoding);apply(dispatch,form,[new FormDataEvent('formdata',{formData:data,bubbles:true})]);return data;}finally{state.constructing=false;}
    }
    class FormData {
        constructor(form=undefined,submitter=null){put(formDataSlots,this,[]);if(form!==undefined){const data=constructData(form,submitter);put(formDataSlots,this,dataState(data));}}
        append(name,value){if(arguments.length<2)throw new TypeError('FormData.append requires two arguments');if(arguments.length>2)throw new TypeError('File/Blob FormData entries are not implemented');const k=scalar(name),v=scalar(value),s=dataState(this);const next=[...s,[k,v]];checkData(next);put(formDataSlots,this,next);}
        delete(name){if(!arguments.length)throw new TypeError('name required');const k=scalar(name),s=dataState(this),next=[];for(let i=0;i<s.length;i++)if(s[i][0]!==k)next[next.length]=s[i];put(formDataSlots,this,next);}
        get(name){if(!arguments.length)throw new TypeError('name required');const k=scalar(name),s=dataState(this);for(let i=0;i<s.length;i++)if(s[i][0]===k)return s[i][1];return null;}
        getAll(name){if(!arguments.length)throw new TypeError('name required');const k=scalar(name),s=dataState(this),out=[];for(let i=0;i<s.length;i++)if(s[i][0]===k)out[out.length]=s[i][1];return out;}
        has(name){if(!arguments.length)throw new TypeError('name required');const k=scalar(name),s=dataState(this);for(let i=0;i<s.length;i++)if(s[i][0]===k)return true;return false;}
        set(name,value){if(arguments.length<2)throw new TypeError('FormData.set requires two arguments');if(arguments.length>2)throw new TypeError('File/Blob FormData entries are not implemented');const k=scalar(name),v=scalar(value),s=dataState(this),next=[];let found=false;for(let i=0;i<s.length;i++){if(s[i][0]===k){if(!found)next[next.length]=[k,v];found=true;}else next[next.length]=s[i];}if(!found)next[next.length]=[k,v];checkData(next);put(formDataSlots,this,next);}
        *entries(){for(let i=0;i<dataState(this).length;i++){const e=dataState(this)[i];yield [e[0],e[1]];}}
        *keys(){for(let i=0;i<dataState(this).length;i++)yield dataState(this)[i][0];}
        *values(){for(let i=0;i<dataState(this).length;i++)yield dataState(this)[i][1];}
        forEach(callback,thisArg=undefined){if(typeof callback!=='function')throw new TypeError('callback required');for(let i=0;i<dataState(this).length;i++){const e=dataState(this)[i];apply(callback,thisArg,[e[1],e[0],this]);}}
        [Symbol.iterator](){return apply(FormData.prototype.entries,this,[]);}
    }
    class SubmitEvent extends Event {
        constructor(type,options={}){if(!arguments.length)throw new TypeError('Event type is required');options??={};super(type,options);const submitter=options.submitter??null;if(submitter!==null){const s=info(submitter);if(s.namespace!=='http://www.w3.org/1999/xhtml'||s.type!==1)throw new TypeError('submitter must be an HTMLElement');}put(submitSlots,this,{submitter});}
        get submitter(){return slot(submitSlots,this).submitter;}
    }
    class FormDataEvent extends Event {
        constructor(type,options){const data=options?.formData;if(arguments.length<2||!get(formDataSlots,data))throw new TypeError('FormDataEvent requires FormData');super(type,options);put(formDataEventSlots,this,{data});}
        get formData(){return slot(formDataEventSlots,this).data;}
    }
    function checkControl(node,report=false){const id=key(node);if(!op('will_validate',id)||op('validity',id).valid)return true;const show=apply(dispatch,node,[new Event('invalid',{cancelable:true})]);if(report&&show&&op('focusable',id)&&!op('validity',id).valid)focusElement(node);return false;}
    function checkForm(form,report=false){const invalid=op('invalid_controls',formId(form));let first=null;for(let i=0;i<invalid.length;i++){const n=wrap(invalid[i]);if(apply(dispatch,n,[new Event('invalid',{cancelable:true})])&&first===null&&op('focusable',invalid[i]))first=n;}if(report&&first!==null&&!op('validity',key(first)).valid)focusElement(first);return invalid.length===0;}
    function submitForm(form,submitter=null,direct=false){
        const id=formId(form),state=formState(form);op('form_submitter',id,submitter===null?'null':String(key(submitter)));
        if(!op('info',id).active||state.constructing||!direct&&state.firing)return;
        if(!direct){state.firing=true;try{if(op('idl_attr',id,'novalidate')===null&&(submitter===null||op('idl_attr',key(submitter),'formnovalidate')===null)&&!checkForm(form,true))return;if(!apply(dispatch,form,[new SubmitEvent('submit',{submitter,bubbles:true,cancelable:true})]))return;}finally{state.firing=false;}}
        if(!op('info',id).active)return;
        // Event handlers can change owner, type, values, action and target. Rust
        // rechecks all native identities and bounds after the callbacks.
        if(submitter!==null&&!op('submit_button',key(submitter)))return;
        if(submitter!==null&&op('form_owner',key(submitter))!==id)return;
        const data=constructData(form,submitter,true);op('form_navigate',id,submitter===null?'null':String(key(submitter)),'{"encoding":'+stringify(get(submissionEncodingSlots,data))+',"entries":'+encodeEntries(data)+'}');
    }
    function resetForm(form){const id=formId(form),s=formState(form);if(s.resetting)return;s.resetting=true;try{if(apply(dispatch,form,[new Event('reset',{__proto__:null,bubbles:true,cancelable:true}),trustedDispatch]))op('form_reset',id);}finally{s.resetting=false;}}
    class HTMLFieldSetElement extends HTMLElement {get form(){return wrap(op('form_owner',key(this)));}}
    class HTMLObjectElement extends HTMLElement {get form(){return wrap(op('form_owner',key(this)));}}
    class HTMLFormElement extends HTMLElement {
        get elements(){formId(this);return liveCollection(this,'controls',true,'controls');}
        get length(){return op('form_controls',formId(this)).length;}
        get action(){return op('form_action',formId(this));}set action(v){op('set_idl_attr',formId(this),'action',String(v));}
        get method(){const v=(op('idl_attr',formId(this),'method')??'').toLowerCase();return v==='post'||v==='dialog'?v:'get';}set method(v){op('set_idl_attr',formId(this),'method',String(v));}
        get enctype(){const v=(op('idl_attr',formId(this),'enctype')??'').toLowerCase();return v==='multipart/form-data'||v==='text/plain'?v:'application/x-www-form-urlencoded';}set enctype(v){op('set_idl_attr',formId(this),'enctype',String(v));}
        get encoding(){return this.enctype;}set encoding(v){this.enctype=v;}
        get noValidate(){return op('idl_attr',formId(this),'novalidate')!==null;}set noValidate(v){v?op('set_idl_attr',formId(this),'novalidate',''):op('remove_idl_attr',formId(this),'novalidate');}
        submit(){submitForm(this,null,true);}
        requestSubmit(submitter=null){submitForm(this,submitter);}
        reset(){resetForm(this);}
        checkValidity(){return checkForm(this);}
        reportValidity(){return checkForm(this,true);}
    }
    const labelId=node=>{const id=key(node);if(op('info',id).namespace!=='http://www.w3.org/1999/xhtml'||op('info',id).local!=='label')throw new TypeError('Illegal HTMLLabelElement receiver');return id;};
    class HTMLLabelElement extends HTMLElement {
        get control(){return wrap(op('label_control',labelId(this)));}
        get form(){const control=op('label_control',labelId(this));return control===null?null:wrap(op('form_owner',control));}
        get htmlFor(){return op('idl_attr',labelId(this),'for')??'';}set htmlFor(value){op('set_idl_attr',labelId(this),'for',String(value));}
    }
    class HTMLMeterElement extends HTMLElement {}
    class HTMLProgressElement extends HTMLElement {}
    class HTMLOutputElement extends HTMLElement {}
    class HTMLButtonElement extends HTMLElement {get type(){return op('input_type',key(this));}set type(v){op('set_idl_attr',key(this),'type',String(v));}}
    const selectOptions=node=>{selectId(node);return liveCollection(node,'options',true,'options');};
    class HTMLOptGroupElement extends HTMLElement {}
    class HTMLSelectElement extends HTMLElement {
        get options(){return selectOptions(this);}
        get selectedOptions(){selectId(this);return liveCollection(this,'selectedOptions',true);}
        get selectedIndex(){return op('selected_index',selectId(this));}set selectedIndex(v){op('set_selected_index',selectId(this),String(v>>0));}
        get value(){return op('value',selectId(this));}set value(v){op('set_value',selectId(this),String(v));}
        get length(){return collectionCurrent(collectionState(selectOptions(this),true)).length;}
        set length(value){op('select_length',selectId(this),String(value>>>0));flushScripts();}
        item(index){selectId(this);if(!arguments.length)throw new TypeError('Index required');index=index>>>0;const values=collectionCurrent(collectionState(selectOptions(this),true));return index<values.length?wrap(values[index]):null;}
        namedItem(name){selectId(this);if(!arguments.length)throw new TypeError('Name required');name=`${name}`;return collectionNamedFirst(collectionState(selectOptions(this),true),name);}
        add(element,before=null){const id=selectId(this);if(!arguments.length)throw new TypeError('Option required');addOption(id,element,before);}
        remove(index){const id=selectId(this);if(!arguments.length)op('remove',id);else op('select_remove',id,String(index>>0));}
        get type(){return op('idl_attr',selectId(this),'multiple')===null?'select-one':'select-multiple';}
    }
    class HTMLOptionElement extends HTMLElement {
        get selected(){return op('selected',optionNode(this));}set selected(v){op('set_selected',optionNode(this),String(!!v));}
        get defaultSelected(){return op('idl_attr',optionNode(this),'selected')!==null;}set defaultSelected(v){v?op('set_idl_attr',optionNode(this),'selected',''):op('remove_idl_attr',optionNode(this),'selected');}
        get value(){return op('value',optionNode(this));}set value(v){op('set_value',optionNode(this),String(v));}
        get index(){return op('option_index',optionNode(this));}
        get text(){return op('option_text',optionNode(this));}set text(value){const id=optionNode(this);value=`${value}`;op('set_text',id,value);flushScripts();}
        get form(){return wrap(op('option_form',optionNode(this)));}
        get label(){return op('idl_attr',optionNode(this),'label')??op('option_text',optionNode(this));}set label(value){op('set_idl_attr',optionNode(this),'label',`${value}`);}
    }
    function Option(text='',value=undefined,defaultSelected=false,selected=false){if(!new.target)throw new TypeError('Option requires new');text=`${text}`;value=value===undefined?null:`${value}`;const init={__proto__:null,value:null,default_selected:!!defaultSelected,selected:!!selected};const id=op('option_create',0,text,stringify(init));if(value!==null)op('set_idl_attr',id,'value',value);return wrap(id);}
    define(Option,'prototype',{value:HTMLOptionElement.prototype,writable:false});
    for(const cls of [HTMLInputElement,HTMLTextAreaElement,HTMLButtonElement,HTMLSelectElement]){
        define(cls.prototype,'form',{configurable:true,get(){return wrap(op('form_owner',key(this)));}});
        define(cls.prototype,'willValidate',{configurable:true,get(){return op('will_validate',key(this));}});
        define(cls.prototype,'validity',{configurable:true,get(){const id=key(this),state=Object.create(null);for(const name of ['valid','valueMissing','customError'])define(state,name,{enumerable:true,get(){return op('validity',id)[name];}});for(const name of ['typeMismatch','patternMismatch','tooLong','tooShort','rangeUnderflow','rangeOverflow','stepMismatch','badInput'])define(state,name,{enumerable:true,value:false});return state;}});
        define(cls.prototype,'validationMessage',{configurable:true,get(){return op('validation_message',key(this));}});
        define(cls.prototype,'setCustomValidity',{configurable:true,writable:true,value(message){if(!arguments.length)throw new TypeError('message required');op('custom_validity',key(this),String(message));}});
        define(cls.prototype,'checkValidity',{configurable:true,writable:true,value(){return checkControl(this);}});
        define(cls.prototype,'reportValidity',{configurable:true,writable:true,value(){return checkControl(this,true);}});
        for(const [name,attr] of [['required','required'],['multiple','multiple'],['formNoValidate','formnovalidate']])define(cls.prototype,name,{configurable:true,get(){return op('idl_attr',key(this),attr)!==null;},set(v){v?op('set_idl_attr',key(this),attr,''):op('remove_idl_attr',key(this),attr);}});
        for(const [name,attr] of [['formAction','formaction'],['formMethod','formmethod'],['formEnctype','formenctype'],['formTarget','formtarget']])define(cls.prototype,name,{configurable:true,get(){return op('idl_attr',key(this),attr)??'';},set(v){op('set_idl_attr',key(this),attr,String(v));}});
    }
    define(HTMLInputElement.prototype,'checked',{configurable:true,get(){return op('checked',key(this));},set(v){op('set_checked',key(this),String(!!v));}});
    define(HTMLInputElement.prototype,'defaultChecked',{configurable:true,get(){return op('idl_attr',key(this),'checked')!==null;},set(v){v?op('set_idl_attr',key(this),'checked',''):op('remove_idl_attr',key(this),'checked');}});
    define(HTMLInputElement.prototype,'type',{configurable:true,get(){return op('input_type',key(this));},set(v){op('set_idl_attr',key(this),'type',String(v));}});
    for(const cls of [HTMLMeterElement,HTMLProgressElement,HTMLOutputElement,HTMLLabelElement,HTMLFormElement,HTMLFieldSetElement,HTMLObjectElement,HTMLButtonElement,HTMLSelectElement,HTMLOptGroupElement,HTMLOptionElement,FormData,SubmitEvent,FormDataEvent])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});

    const animated=new WeakMap(),animatedClasses=new WeakMap();
    const animatedNode=value=>{const node=get(animated,value);if(!node)throw new TypeError('Illegal SVGAnimatedString receiver');return node;};
    class SVGAnimatedString {
        constructor(token,node){if(token!==secret)throw new TypeError('Illegal constructor');put(animated,this,node);}
        get baseVal(){return op('idl_attr',key(animatedNode(this)),'class')??'';}
        set baseVal(value){op('set_idl_attr',key(animatedNode(this)),'class',`${value}`);}
        get animVal(){return op('idl_attr',key(animatedNode(this)),'class')??'';}
    }
    class SVGElement extends Element {
        get className(){if(elementInfo(this).namespace!=='http://www.w3.org/2000/svg')throw new TypeError('Illegal SVGElement receiver');let value=get(animatedClasses,this);if(!value){value=new SVGAnimatedString(secret,this);put(animatedClasses,this,value);}return value;}
    }
    class MathMLElement extends Element {}
    for(const cls of [HTMLElement,HTMLScriptElement,HTMLLinkElement,HTMLInputElement,HTMLTextAreaElement,SVGElement,MathMLElement,SVGAnimatedString])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    class HTMLTemplateElement extends HTMLElement {get content(){return wrap(op('template_content',key(this)));}}
    class DOMStringMap {constructor(){throw new TypeError('Illegal constructor');}}
    define(DOMStringMap.prototype,Symbol.toStringTag,{value:'DOMStringMap',configurable:true});
    const datasets=new WeakMap(),datasetTargets=new WeakMap();
    const datasetOrder={__proto__:null,set(target,name,value,receiver){if(typeof name==='string'&&get(datasetTargets,receiver)===target)receiver=target;return cSet(target,name,value,receiver);},ownKeys(target){const keys=cKeys(target),out=[];for(let i=0;i<keys.length;i++)if(typeof keys[i]==='string')define(out,String(out.length),{__proto__:null,value:keys[i],writable:true,enumerable:true,configurable:true});for(let i=0;i<keys.length;i++)if(typeof keys[i]==='symbol')define(out,String(out.length),{__proto__:null,value:keys[i],writable:true,enumerable:true,configurable:true});return out;}};
    for(const [prototype,namespace] of [[HTMLElement.prototype,'http://www.w3.org/1999/xhtml'],[SVGElement.prototype,'http://www.w3.org/2000/svg'],[MathMLElement.prototype,'http://www.w3.org/1998/Math/MathML']]){
        const getter=function(){if(elementInfo(this).namespace!==namespace)throw new TypeError('Illegal dataset receiver');let value=get(datasets,this);if(!value){const target=op('dataset_object',key(this),'','',DOMStringMap.prototype,DOMException);value=new CollectionProxy(target,datasetOrder);put(datasetTargets,value,target);put(datasets,this,value);}return value;};
        define(getter,'name',{value:'get dataset',configurable:true});
        define(prototype,'dataset',{get:getter,enumerable:true,configurable:true});
    }
    define(globalThis,'DOMStringMap',{value:DOMStringMap,writable:true,configurable:true});
    class Document extends Node {
        get characterSet(){return op('document_encoding',key(this));}
        get charset(){return op('document_encoding',key(this));}
        get inputEncoding(){return op('document_encoding',key(this));}
        get doctype(){if(op('info',key(this)).type!==9)throw new TypeError('Illegal Document receiver');return wrap(op('document_doctype',key(this)));}
        get compatMode(){if(op('info',key(this)).type!==9)throw new TypeError('Illegal Document receiver');return op('compat_mode',key(this));}
        get implementation(){return implementationFor(documentKey(this));}
        get cookie(){return documentKey(this)===0?cookieCall(false,''):'';}
        set cookie(value){const id=documentKey(this);value=`${value}`;if(id===0)cookieCall(true,value);}
        get forms(){if(op('info',key(this)).type!==9)throw new TypeError('Illegal Document receiver');return liveCollection(this,'forms',true);}
        get documentElement(){return wrap(op('document_element',key(this)));}
        get head(){return wrap(op('document_head',key(this)));}
        get body(){return wrap(op('document_body',key(this)));}
        get title(){return op('title',documentKey(this));}set title(v){const id=documentKey(this);op('set_title',id,`${v}`);}
        get URL(){return op('document_url',documentKey(this));}
        get documentURI(){return op('document_url',documentKey(this));}
        get baseURI(){return op('node_base_uri',key(this));}
        get currentScript(){return documentKey(this)===0?wrap(op('current_script')):null;}
        get readyState(){return documentKey(this)===0?readyState:'complete';}
        get defaultView(){return documentKey(this)===0?windowGlobal:null;}
        get contentType(){documentKey(this);return 'text/html';}
        get activeElement(){if(op('info',key(this)).type!==9)throw new TypeError('Illegal Document receiver');return wrap(op('active_element',key(this)));}
        createElementNS(namespace,name){if(arguments.length<2)throw new TypeError('createElementNS requires two arguments');if(op('info',key(this)).type!==9)throw new TypeError('Illegal Document receiver');return wrap(op('create_ns',key(this),namespace==null?'':`${namespace}`,`${name}`));}
        getElementById(id){const owner=documentKey(this);if(!arguments.length)throw new TypeError('ID required');return wrap(op('find_id',owner,`${id}`));}
        adoptNode(node) {
            const owner = documentKey(this);
            if (!arguments.length) throw new TypeError('Node required');
            return wrap(op('adopt_node', owner, `${key(node)}`));
        }
        createDocumentFragment(){return wrap(op('create_fragment',documentKey(this)));}
        createElement(tag){const owner=documentKey(this);if(!arguments.length)throw new TypeError('Tag required');return wrap(op('create',owner,`${tag}`));}
        createTextNode(text){const owner=documentKey(this);if(!arguments.length)throw new TypeError('createTextNode requires an argument');return wrap(op('create_text',owner,`${text}`));}
        createProcessingInstruction(target,data){if(op('info',key(this)).type!==9)throw new TypeError('Illegal Document receiver');if(arguments.length<2)throw new TypeError('Two arguments required');target=`${target}`;data=`${data}`;return wrap(op('create_pi',key(this),target,data));}
        createComment(text){const owner=documentKey(this);if(!arguments.length)throw new TypeError('createComment requires an argument');return wrap(op('create_comment',owner,`${text}`));}
    }
    for(const name of ['doctype','compatMode','implementation','adoptNode'])define(Document.prototype,name,{...cDescriptor(Document.prototype,name),enumerable:true});
    // Native brands and JSON primitives, never page-overridden DOM properties,
    // instanceof/Symbol.hasInstance, array methods or JSON toJSON hooks.
    const batch=(receiver,name,nodes,type)=>{
        const id=key(receiver);if(op('info',id).type!==type)throw new TypeError('Illegal mutation receiver');
        let encoded='[';
        for(let index=0;index<nodes.length;index++){
            const node=nodes[index];
            encoded+=(index?',':'')+(has(ids,node)?'{"node":'+key(node)+'}':stringify(`${node}`));
        }
        op('batch',id,name,encoded+']');flushScripts();
    };
    for(const [cls,type,parent,child] of [[Element,1,true,true],[Document,9,true,false],[DocumentFragment,11,true,false],[CharacterData,3,false,true],[DocumentType,10,false,true]]){
        const unscopables=Object.create(null),names=parent?['prepend','append','replaceChildren']:[];
        if(child)names.push('before','after','replaceWith','remove');
        for(const name of names){
            const method={ [name](...nodes){
                const id=key(this),actual=op('info',id).type;
                if(type===3?actual!==3&&actual!==7&&actual!==8:actual!==type)throw new TypeError('Illegal mutation receiver');
                if(name==='remove')op('remove',id);else batch(this,name,nodes,actual);
            }}[name];
            define(cls.prototype,name,{value:method,writable:true,enumerable:true,configurable:true});
            define(unscopables,name,{value:true,writable:true,enumerable:true,configurable:true});
        }
        define(cls.prototype,Symbol.unscopables,{value:unscopables,configurable:true});
    }
    for(const name of ['children','firstElementChild','querySelector','querySelectorAll']){const d=cDescriptor(Node.prototype,name);for(const cls of [Element,Document,DocumentFragment])define(cls.prototype,name,d);delete Node.prototype[name];}
    define(Element.prototype,'webkitMatchesSelector',{value:Element.prototype.matches,writable:true,enumerable:true,configurable:true});
    for(const cls of [Element,Document,DocumentFragment])define(cls.prototype,'lastElementChild',{configurable:true,enumerable:true,get(){const nodes=op('collection_read',parentKey(this),'elementIds').ids;return nodes.length?wrap(nodes[nodes.length-1]):null;}});
    const labelListId=node=>{const id=key(node),i=op('info',id);if(i.namespace!=='http://www.w3.org/1999/xhtml'||(i.local!=='input'&&i.local!=='button'&&i.local!=='select'&&i.local!=='textarea'&&i.local!=='meter'&&i.local!=='progress'&&i.local!=='output'))throw new TypeError('Illegal labelable receiver');return id;};
    for(const cls of [HTMLInputElement,HTMLTextAreaElement,HTMLButtonElement,HTMLSelectElement,HTMLMeterElement,HTMLProgressElement,HTMLOutputElement])define(cls.prototype,'labels',{configurable:true,enumerable:true,get(){const id=labelListId(this);return op('collection_labels_supported',id)?liveCollection(this,'labels'):null;}});
    // Each wrapper represents only the broker-granted current document area.
    const storageNative=globalThis.__rook_storage;delete globalThis.__rook_storage;
    const cookieCall=(set,value)=>{try{return cookieNative(set,value)}catch(e){const message=`${e.message}`;for(const name of ['SecurityError','QuotaExceededError'])if(message.startsWith(name+':'))throw new DOMException(message.slice(name.length+1).trim(),name);throw e;}};
    const storageSlots=new WeakMap(),storageViews=new Map(),storageEventSlots=new WeakMap();
    const storageKind=object=>{if(!has(storageSlots,object))throw new TypeError('Illegal Storage receiver');return get(storageSlots,object);};
    const storageCall=(op,kind,a='',b='')=>{try{return storageNative(op,kind,a,b)}catch(e){const message=`${e.message}`;for(const name of ['SecurityError','QuotaExceededError'])if(message.startsWith(name+':'))throw new DOMException(message.slice(name.length+1).trim(),name);throw e;}};
    class Storage {
        constructor(){throw new TypeError('Illegal constructor');}
        get length(){return storageCall('length',storageKind(this));}
        key(index){const kind=storageKind(this);if(!arguments.length)throw new TypeError('Index required');index=index>>>0;return storageCall('key',kind,index);}
        getItem(key){const kind=storageKind(this);if(!arguments.length)throw new TypeError('Key required');key=`${key}`;return storageCall('get',kind,key);}
        setItem(key,value){const kind=storageKind(this);if(arguments.length<2)throw new TypeError('Key and value required');key=`${key}`;value=`${value}`;storageCall('set',kind,key,value);}
        removeItem(key){const kind=storageKind(this);if(!arguments.length)throw new TypeError('Key required');key=`${key}`;storageCall('remove',kind,key);}
        clear(){storageCall('clear',storageKind(this));}
    }
    for(const name of ['length','key','getItem','setItem','removeItem','clear'])define(Storage.prototype,name,{...cDescriptor(Storage.prototype,name),enumerable:true});
    define(Storage.prototype,Symbol.toStringTag,{value:'Storage',configurable:true});
    const storageView=kind=>{
        storageCall('check',kind);if(mhas(storageViews,kind))return mget(storageViews,kind);
        const target=cCreate(Storage.prototype),member=p=>!!cDescriptor(target,p)||(cProto(target)!==null&&cHas(cProto(target),p));
        const proxy=new CollectionProxy(target,{
            get(t,p,r){if(typeof p!=='string'||member(p))return cGet(t,p,r);const value=storageCall('get',kind,p);return value===null?undefined:value;},
            has(t,p){return cHas(t,p)||(typeof p==='string'&&storageCall('get',kind,p)!==null);},
            ownKeys(t){const out=[],seen=new Set(),keys=storageCall('keys',kind);const add=p=>{if(!apply(originalSetHas,seen,[p])){apply(originalSetAdd,seen,[p]);define(out,String(out.length),{value:p,writable:true,enumerable:true,configurable:true});}};for(let i=0;i<keys.length;i++)add(keys[i]);const own=cKeys(t);for(let i=0;i<own.length;i++)add(own[i]);return out;},
            getOwnPropertyDescriptor(t,p){const own=cDescriptor(t,p);if(own)return own;if(typeof p!=='string'||member(p))return undefined;const value=storageCall('get',kind,p);return value===null?undefined:{value,writable:true,enumerable:true,configurable:true};},
            set(t,p,value,r){if(typeof p!=='string'||member(p))return cSet(t,p,value,r);value=`${value}`;storageCall('set',kind,p,value);return true;},
            defineProperty(t,p,d){if(typeof p!=='string'||member(p))return cDefine(t,p,d);if(d.configurable===false||!cDescriptor(d,'value'))return false;const value=`${d.value}`;storageCall('set',kind,p,value);return true;},
            deleteProperty(t,p){if(typeof p!=='string'||member(p))return cDelete(t,p);storageCall('remove',kind,p);return true;},
            preventExtensions(){return false;}
        });put(storageSlots,proxy,kind);mset(storageViews,kind,proxy);return proxy;
    };
    const storageEventState=event=>{if(!has(storageEventSlots,event))throw new TypeError('Illegal StorageEvent receiver');return get(storageEventSlots,event);};
    const storageNullable=value=>value==null?null:`${value}`;
    const storageWellFormed=String.prototype.toWellFormed;
    const storageURL=value=>apply(storageWellFormed,`${value===undefined?'':value}`,[]);
    class StorageEvent extends Event {
        constructor(type,init={}){if(!arguments.length)throw new TypeError('Event type required');init??={};type=`${type}`;const bubbles=!!init.bubbles,cancelable=!!init.cancelable,composed=!!init.composed,key=storageNullable(init.key),newValue=storageNullable(init.newValue),oldValue=storageNullable(init.oldValue),storageArea=init.storageArea??null;if(storageArea!==null&&!has(storageSlots,storageArea))throw new TypeError('Illegal storageArea');const url=storageURL(init.url);super(type,{__proto__:null,bubbles,cancelable,composed});put(storageEventSlots,this,{__proto__:null,key,oldValue,newValue,url,storageArea});}
        initStorageEvent(type,bubbles=false,cancelable=false,key=null,oldValue=null,newValue=null,url='',storageArea=null){storageEventState(this);if(!arguments.length)throw new TypeError('Event type required');type=`${type}`;key=key==null?null:`${key}`;oldValue=oldValue==null?null:`${oldValue}`;newValue=newValue==null?null:`${newValue}`;url=storageURL(url);if(storageArea!==null&&!has(storageSlots,storageArea))throw new TypeError('Illegal storageArea');const data=eventState(this);if(data.dispatching)return;data.type=type;data.bubbles=!!bubbles;data.cancelable=!!cancelable;data.prevented=data.stop=data.immediate=false;data.target=null;put(storageEventSlots,this,{__proto__:null,key,oldValue,newValue,url,storageArea});}
        get key(){return storageEventState(this).key;}
        get oldValue(){return storageEventState(this).oldValue;}
        get newValue(){return storageEventState(this).newValue;}
        get url(){return storageEventState(this).url;}
        get storageArea(){return storageEventState(this).storageArea;}
    }
    for(const name of ['key','oldValue','newValue','url','storageArea','initStorageEvent'])define(StorageEvent.prototype,name,{...cDescriptor(StorageEvent.prototype,name),enumerable:true});
    define(StorageEvent.prototype,Symbol.toStringTag,{value:'StorageEvent',configurable:true});
    define(globalThis,'localStorage',{configurable:true,enumerable:true,get(){if(this!=null&&this!==globalThis)throw new TypeError('Illegal Window receiver');return storageView(0)}});
    define(globalThis,'sessionStorage',{configurable:true,enumerable:true,get(){if(this!=null&&this!==globalThis)throw new TypeError('Illegal Window receiver');return storageView(1)}});

    define(Document.prototype,'cookie',{...cDescriptor(Document.prototype,'cookie'),enumerable:true});
    const selectMirror=target=>{
        const id=key(target);let proxy;
        const indices=()=>selectOptions(proxy);
        proxy=new CollectionProxy(target,{
            get(t,p,receiver){return collectionIndex(p)?cGet(indices(),p):cGet(t,p,receiver);},
            has(t,p){return collectionIndex(p)?cHas(indices(),p):cHas(t,p);},
            getOwnPropertyDescriptor(t,p){return collectionIndex(p)?cDescriptor(indices(),p):cDescriptor(t,p);},
            set(t,p,value,receiver){if(collectionIndex(p)){setOptionIndex(id,p>>>0,value);return true;}return cSet(t,p,value,receiver);},
            defineProperty(t,p,d){if(collectionIndex(p)){if(d.configurable===false||!cDescriptor(d,'value'))return false;setOptionIndex(id,p>>>0,d.value);return true;}return cDefine(t,p,d);},
            deleteProperty(t,p){if(collectionIndex(p)&&cHas(indices(),p))return false;return cDelete(t,p);},
            ownKeys(t){const count=collectionCurrent(collectionState(indices(),true)).length,out=[];for(let i=0;i<count;i++)define(out,String(i),{value:String(i),writable:true,enumerable:true,configurable:true});const own=cKeys(t);for(let i=0;i<own.length;i++)if(!collectionIndex(own[i]))define(out,String(out.length),{value:own[i],writable:true,enumerable:true,configurable:true});return out;},
            preventExtensions(){return false;}
        });put(ids,proxy,id);put(targets,proxy,true);return proxy;
    };
    class HTMLAnchorElement extends HTMLElement {}
    class HTMLEmbedElement extends HTMLElement {}
    class HTMLFrameElement extends HTMLElement {}
    class HTMLIFrameElement extends HTMLElement {}
    const frameId=node=>{
        const id=key(node),info=op('info',id);
        if(info.namespace!=='http://www.w3.org/1999/xhtml'||info.local!=='iframe')throw new TypeError('Illegal HTMLIFrameElement receiver');
        return id;
    };
    for(const name of ['width','height','srcdoc'])define(HTMLIFrameElement.prototype,name,{
        enumerable:true,configurable:true,
        get(){return op('idl_attr',frameId(this),name)??'';},
        set(value){op('set_idl_attr',frameId(this),name,`${value}`);},
    });
    define(HTMLIFrameElement.prototype,'contentWindow',{enumerable:true,configurable:true,get(){
        const id=frameId(this);return op('frame_message_child',id)?messageWindow('child',id):null;
    }});
    define(HTMLIFrameElement.prototype,'contentDocument',{enumerable:true,configurable:true,get(){frameId(this);return null;}});
    class HTMLMapElement extends HTMLElement {}
    class HTMLMetaElement extends HTMLElement {}
    class HTMLParamElement extends HTMLElement {}
    const assignedSlotNodes = (node, options, elements) => {
        const id = key(node);
        const state = op('info', id);
        if (state.local !== 'slot' || state.namespace !== 'http://www.w3.org/1999/xhtml') {
            throw new TypeError('Illegal HTMLSlotElement receiver');
        }
        if (options != null && typeof options !== 'object' && typeof options !== 'function') {
            throw new TypeError('Invalid AssignedNodesOptions');
        }
        const items = op('assigned_nodes', id, options?.flatten ? 'flatten' : 'direct', elements ? 'elements' : 'nodes');
        const result = [];
        for (let i = 0; i < items.length; i++) result[i] = wrap(items[i]);
        return result;
    };
    class HTMLSlotElement extends HTMLElement {
        assignedNodes(options = undefined) { return assignedSlotNodes(this, options, false); }
        assignedElements(options = undefined) { return assignedSlotNodes(this, options, true); }
    }
    for (const name of ['assignedNodes','assignedElements']) {
        define(HTMLSlotElement.prototype, name, {...cDescriptor(HTMLSlotElement.prototype, name), enumerable: true});
    }
    const namedInterfaces=[[HTMLAnchorElement,'a'],[HTMLEmbedElement,'embed'],[HTMLFrameElement,'frame'],[HTMLIFrameElement,'iframe'],[HTMLMapElement,'map'],[HTMLMetaElement,'meta'],[HTMLParamElement,'param'],[HTMLSlotElement,'slot'],[HTMLImageElement,'img'],[HTMLInputElement,'input'],[HTMLButtonElement,'button'],[HTMLFormElement,'form'],[HTMLFieldSetElement,'fieldset'],[HTMLObjectElement,'object'],[HTMLOutputElement,'output'],[HTMLSelectElement,'select'],[HTMLTextAreaElement,'textarea']];
    for(const cls of [HTMLAnchorElement,HTMLEmbedElement,HTMLFrameElement,HTMLIFrameElement,HTMLMapElement,HTMLMetaElement,HTMLParamElement,HTMLSlotElement])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    const namedInterfaceByTag=new Map();
    for(const [cls,tag] of namedInterfaces){mset(namedInterfaceByTag,tag,cls);const receiver=o=>{const id=key(o),i=op('info',id);if(i.namespace!=='http://www.w3.org/1999/xhtml'||i.local!==tag)throw new TypeError('Illegal name attribute receiver');return id;};const d=cDescriptor({get name(){return op('idl_attr',receiver(this),'name')??'';},set name(v){const id=receiver(this);v=`${v}`;op('set_idl_attr',id,'name',v);}},'name');define(cls.prototype,'name',{...d,enumerable:true});}
    define(HTMLOutputElement.prototype,'form',{configurable:true,get(){return wrap(op('form_owner',key(this)));}});
    for(const cls of [Element,Document]){
        const root=o=>{const id=key(o);if(op('info',id).type!==(cls===Document?9:1))throw new TypeError('Illegal descendant collection receiver');return id;};
        define(cls.prototype,'getElementsByTagName',{configurable:true,writable:true,enumerable:true,value(name){const id=root(this);if(!arguments.length)throw new TypeError('Name required');name=`${name}`;return collectionMake(id,'tag',[],true,'',name);}});
        define(cls.prototype,'getElementsByTagNameNS',{configurable:true,writable:true,enumerable:true,value(ns,name){const id=root(this);if(arguments.length<2)throw new TypeError('Namespace and name required');ns=ns==null?null:`${ns}`;name=`${name}`;const query='['+(ns===null?'null':stringify(ns))+','+stringify(name)+']';return collectionMake(id,'tagNS',[],true,'',query);}});
        define(cls.prototype,'getElementsByClassName',{configurable:true,writable:true,enumerable:true,value(names){const id=root(this);if(!arguments.length)throw new TypeError('Class names required');names=`${names}`;return collectionMake(id,'class',[],true,'',names);}});
    }
    define(Document.prototype,'getElementsByName',{configurable:true,writable:true,enumerable:true,value(name){const id=key(this);if(op('info',id).type!==9)throw new TypeError('Illegal Document receiver');if(!arguments.length)throw new TypeError('Name required');name=`${name}`;return collectionMake(id,'name',[],false,'',name);}});
    const formMirror=target=>{
        const id=key(target),groups=new Map();let proxy,version=null,values=[],names=[],supported=new Set();
        const current=()=>{const v=op('collection_form_version',id);if(version!==v){const s=op('collection_form_snapshot',id);values=s.ids;names=s.names;supported=new Set();for(let i=0;i<names.length;i++)apply(originalSetAdd,supported,[names[i]]);version=s.version;}};
        const named=p=>{if(typeof p!=='string'||p===''||collectionIndex(p))return null;current();if(!apply(originalSetHas,supported,[p]))return null;const s=op('collection_form_named',id,p);if(s.ids.length===1)return wrap(s.ids[0]);if(s.ids.length>1){const cache=s.source+':'+p;if(!mhas(groups,cache))mset(groups,cache,collectionMake(id,s.source===1?'formNamedImages':'formNamedControls',[],false,'radio',p));return mget(groups,cache);}return null;};
        const index=p=>{if(!collectionIndex(p))return null;current();return (p>>>0)<values.length?wrap(values[p>>>0]):null;};
        const visible=p=>{if(typeof p!=='string'||cDescriptor(target,p)||(collectionIndex(p)&&index(p)!==null))return false;current();return apply(originalSetHas,supported,[p]);};
        proxy=new CollectionProxy(target,{
            get(t,p,r){if(collectionIndex(p)){const n=index(p);return n===null?cGet(t,p,r):n;}if(cDescriptor(t,p))return cGet(t,p,r);const n=named(p);return n===null?cGet(t,p,r):n;},
            has(t,p){if(collectionIndex(p))return index(p)!==null||cHas(t,p);return cDescriptor(t,p)!==undefined||named(p)!==null||cHas(t,p);},
            getOwnPropertyDescriptor(t,p){if(collectionIndex(p)){const n=index(p);return n===null?cDescriptor(t,p):{value:n,writable:false,enumerable:true,configurable:true};}const own=cDescriptor(t,p);if(own)return own;const n=named(p);return n===null?undefined:{value:n,writable:false,enumerable:false,configurable:true};},
            set(t,p,value,r){if(collectionIndex(p)&&index(p)!==null)return false;return cSet(t,p,value,r);},
            defineProperty(t,p,d){if(collectionIndex(p))return false;if(typeof p==='string'){current();if(apply(originalSetHas,supported,[p]))return false;}return cDefine(t,p,d);},
            deleteProperty(t,p){if(collectionIndex(p))return index(p)===null;if(visible(p))return false;return cDelete(t,p);},
            ownKeys(t){current();const out=[],seen=new Set();const add=p=>{if(!apply(originalSetHas,seen,[p])){apply(originalSetAdd,seen,[p]);define(out,String(out.length),{value:p,writable:true,enumerable:true,configurable:true});}};for(let i=0;i<values.length;i++)add(String(i));for(let i=0;i<names.length;i++)if(visible(names[i]))add(names[i]);const own=cKeys(t);for(let i=0;i<own.length;i++)add(own[i]);return out;},
            preventExtensions(){return false;}
        });put(ids,proxy,id);put(targets,proxy,true);return proxy;
    };
    const constructNode=(id,target)=>{const node=wrap(id),proto=target?.prototype;if(proto!==null&&(typeof proto==='object'||typeof proto==='function'))cSetProto(node,proto);return node;};
    function wrap(id){if(id==null)return null;if(mhas(wrappers,id))return mget(wrappers,id);const state=op('info',id),type=state.type;const cls=(type===9?Document:type===1?(state.namespace==='http://www.w3.org/1999/xhtml'?(mget(namedInterfaceByTag,state.local)??(state.local==='img'?HTMLImageElement:state.local==='canvas'?HTMLCanvasElement:state.local==='template'?HTMLTemplateElement:state.local==='script'?HTMLScriptElement:state.local==='link'?HTMLLinkElement:state.local==='meter'?HTMLMeterElement:state.local==='progress'?HTMLProgressElement:state.local==='output'?HTMLOutputElement:state.local==='input'?HTMLInputElement:state.local==='textarea'?HTMLTextAreaElement:state.local==='label'?HTMLLabelElement:state.local==='form'?HTMLFormElement:state.local==='fieldset'?HTMLFieldSetElement:state.local==='object'?HTMLObjectElement:state.local==='button'?HTMLButtonElement:state.local==='select'?HTMLSelectElement:state.local==='optgroup'?HTMLOptGroupElement:state.local==='option'?HTMLOptionElement:HTMLElement)):state.namespace==='http://www.w3.org/2000/svg'?SVGElement:state.namespace==='http://www.w3.org/1998/Math/MathML'?MathMLElement:Element):type===10?DocumentType:type===11?(state.shadow?ShadowRoot:DocumentFragment):type===3?Text:type===7?ProcessingInstruction:type===8?Comment:Node);let node=cCreate(cls.prototype);put(targets,node,true);put(ids,node,id);if(type===1&&state.namespace==='http://www.w3.org/1999/xhtml'&&state.local==='select')node=selectMirror(node);if(type===1&&state.namespace==='http://www.w3.org/1999/xhtml'&&state.local==='form')node=formMirror(node);mset(wrappers,id,node);return node;}
    function getHandler(target,type){const table=get(handlers,target);if(table&&mhas(table,type))return mget(table,type);if(!has(ids,target)||op('info',key(target)).type!==1)return null;const source=op('handler',key(target),'on'+type);return source===null?null:new Function('event',source);}
    for(const type of ['click','input','change','submit','load','error','DOMContentLoaded','focus','blur','focusin','focusout','keydown','keyup','beforeinput','select','selectionchange','invalid','reset','formdata','resize','scroll','popstate','hashchange','message','messageerror']){
        const descriptor={configurable:true,get(){return getHandler(this,type);},set(value){let table=get(handlers,this);if(!table)put(handlers,this,table=new Map());mset(table,type,typeof value==='function'?value:null);}};
        define(Node.prototype,'on'+type,descriptor);define(globalThis,'on'+type,descriptor);
    }
    let readyState='loading';
// Installed inside the private DOM closure: native state is never stored on page objects.
    const cssString=value=>`${value}`;
    const styleSlots=new WeakMap(),inlineStyles=new Map(),StyleProxy=globalThis.Proxy;
    const styleState=receiver=>{const state=get(styleSlots,receiver);if(!state)throw new TypeError('Illegal CSSStyleDeclaration receiver');return state;};
    define(Document.prototype,'elementFromPoint',{configurable:true,writable:true,value:function(x,y){if(key(this)!==0)throw new TypeError('Illegal Document receiver');if(arguments.length<2)throw new TypeError('Two coordinates required');return wrap(op('geometry_hit',0,`${+x}`,`${+y}`));}});
    const readStyle=receiver=>{const state=styleState(receiver);return op(state.readOnly?'style_computed':'style_inline',state.id,state.pseudo);};
    const styleEntry=(receiver,name)=>{for(const entry of readStyle(receiver).entries)if(entry.name===name)return entry;return null;};
    const writableStyle=receiver=>{const state=styleState(receiver);if(state.readOnly)throw new DOMException('Computed style is read-only','NoModificationAllowedError');return state;};
    class CSSStyleDeclaration {
        constructor(token){if(token!==secret)throw new TypeError('Illegal constructor');}
        get cssText(){return readStyle(this).cssText;}
        set cssText(value){const state=writableStyle(this);op('style_text',state.id,cssString(value));}
        get length(){return readStyle(this).entries.length;}
        get parentRule(){styleState(this);return null;}
        item(index){const entries=readStyle(this).entries;return entries[index>>>0]?.name??'';}
        getPropertyValue(name){if(!arguments.length)throw new TypeError('Property name required');name=cssString(name);if(!name.startsWith('--'))name=name.toLowerCase();const state=styleState(this);return op(state.readOnly?'style_computed_value':'style_value',state.id,name,state.pseudo);}
        getPropertyPriority(name){if(!arguments.length)throw new TypeError('Property name required');name=cssString(name);if(!name.startsWith('--'))name=name.toLowerCase();const state=styleState(this);if(state.readOnly)return '';return op('style_priority',state.id,name);}
        setProperty(name,value,priority=''){if(arguments.length<2)throw new TypeError('Name and value required');const state=writableStyle(this);name=cssString(name);value=value==null?'':cssString(value);priority=priority==null?'':cssString(priority);op('style_set',state.id,name,stringify({__proto__:null,value,priority}));}
        removeProperty(name){if(!arguments.length)throw new TypeError('Property name required');const state=writableStyle(this);return op('style_remove',state.id,cssString(name));}
        *[Symbol.iterator](){for(let i=0;i<this.length;i++)yield this.item(i);}
    }
    define(CSSStyleDeclaration.prototype,Symbol.toStringTag,{value:'CSSStyleDeclaration',configurable:true});
    const makeStyle=(id,readOnly,pseudo='')=>{
        const target=new CSSStyleDeclaration(secret),state={id,readOnly,pseudo};put(styleSlots,target,state);
        const index=prop=>typeof prop==='string'&&/^(0|[1-9][0-9]*)$/.test(prop)&&prop.length<10;
        const proxy=new StyleProxy(target,{
            get(target,prop,receiver){if(index(prop))return readStyle(receiver).entries[Number(prop)]?.name;return Reflect.get(target,prop,receiver);},
            set(target,prop,value,receiver){if(index(prop))throw new TypeError('Indexed CSS property is read-only');return Reflect.set(target,prop,value,receiver);},
            ownKeys(target){return [...readStyle(target).entries.map((_,i)=>String(i)),...Reflect.ownKeys(target)];},
            getOwnPropertyDescriptor(target,prop){if(index(prop)){const value=readStyle(target).entries[Number(prop)]?.name;if(value!==undefined)return {value,writable:false,enumerable:true,configurable:true};}return Object.getOwnPropertyDescriptor(target,prop);}
        });put(styleSlots,proxy,state);return proxy;
    };
    const styleProperties=op('style_properties');
    for(const property of styleProperties){const descriptor={configurable:true,enumerable:true,get(){return this.getPropertyValue(property);},set(value){this.setProperty(property,value);}};define(CSSStyleDeclaration.prototype,property,descriptor);const camel=property.replace(/-([a-z])/g,(_,c)=>c.toUpperCase());if(camel!==property)define(CSSStyleDeclaration.prototype,camel,descriptor);}
    for(const cls of [HTMLElement,SVGElement,MathMLElement])define(cls.prototype,'style',{configurable:true,enumerable:true,get(){const id=key(this);let style=mget(inlineStyles,id);if(!style){op('style_inline',id);style=makeStyle(id,false);mset(inlineStyles,id,style);}return style;},set(value){const style=this.style;style.cssText=value;}});
    const getComputedStyle=(element,pseudo=null)=>{
        const id=key(element), selector=pseudo==null?'':cssString(pseudo);
        if(selector!==''&&!/^:{1,2}(before|after)$/i.test(selector))throw new DOMException('Pseudo-element style is not implemented','NotSupportedError');
        op('style_computed_check',id,selector);
        return makeStyle(id,true,selector);
    };
    const numberToString=Number.prototype.toString;
    const CSS={
        supports(property,value){if(!arguments.length)throw new TypeError('CSS.supports requires an argument');property=cssString(property);if(arguments.length===1){const match=/^\s*\(\s*([-a-zA-Z0-9_]+)\s*:\s*([\s\S]*)\)\s*$/.exec(property);return match?op('css_supports',0,match[1],match[2]):false;}return op('css_supports',0,property.startsWith('--')?property:property.toLowerCase(),cssString(value));},
        escape(value){
            if(!arguments.length)throw new TypeError('CSS.escape requires an argument');
            const input=cssString(value);
            if(input==='-')return '\\-';
            let result='';
            for(let index=0;index<input.length;index++){
                const code=apply(originalCharCodeAt,input,[index]);
                const digit=code>=48&&code<=57;
                if(code===0)result+='\uFFFD';
                else if(code<32||code===127||digit&&(index===0||index===1&&input[0]==='-'))
                    result+='\\'+apply(numberToString,code,[16])+' ';
                else if(code>=128||code===45||code===95||digit||code>=65&&code<=90||code>=97&&code<=122)
                    result+=input[index];
                else result+='\\'+input[index];
            }
            return result;
        }
    };
    Object.assign(globalThis,{CSSStyleDeclaration,CSS,getComputedStyle});


    const mediaLists=new Map(),mediaSlots=new WeakMap(),mediaEventSlots=new WeakMap();let mediaListCount=0;
    const mediaData=object=>{const d=get(mediaSlots,object);if(!d)throw new TypeError('Illegal MediaQueryList receiver');return d;};
    class MediaQueryList extends EventTarget {
        constructor(token,query){super();if(token!==secret)throw new TypeError('Illegal constructor');const data=op('media_query',0,query);put(mediaSlots,this,{__proto__:null,query,media:data.media,last:data.matches});}
        get media(){return mediaData(this).media;}
        get matches(){return op('media_matches',0,mediaData(this).query);}
        addListener(callback){mediaData(this);apply(addEvent,this,['change',callback]);}
        removeListener(callback){mediaData(this);apply(removeEvent,this,['change',callback]);}
        get onchange(){mediaData(this);return getHandler(this,'change');}
        set onchange(value){mediaData(this);let table=get(handlers,this);if(!table)put(handlers,this,table=new Map());mset(table,'change',typeof value==='function'?value:null);}
    }
    class MediaQueryListEvent extends Event {
        constructor(type,options={}){if(!arguments.length)throw new TypeError('Event type is required');super(type,options);put(mediaEventSlots,this,{__proto__:null,media:cssString(options?.media??''),matches:!!options?.matches});}
        get media(){const d=get(mediaEventSlots,this);if(!d)throw new TypeError('Illegal MediaQueryListEvent receiver');return d.media;}
        get matches(){const d=get(mediaEventSlots,this);if(!d)throw new TypeError('Illegal MediaQueryListEvent receiver');return d.matches;}
    }
    for(const cls of [MediaQueryList,MediaQueryListEvent])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    const addEvent=EventTarget.prototype.addEventListener,removeEvent=EventTarget.prototype.removeEventListener;
    const matchMedia=function(query){if(!arguments.length)throw new TypeError('matchMedia requires an argument');query=cssString(query);if(mediaListCount>=128)throw new RangeError('MediaQueryList lifetime count limit exceeded');const m=new MediaQueryList(secret,query);mset(mediaLists,mediaListCount++,m);return m;};
    Object.assign(globalThis,{matchMedia,MediaQueryList,MediaQueryListEvent});
    for(const [name,field] of [['scrollX','left'],['pageXOffset','left'],['scrollY','top'],['pageYOffset','top']])define(globalThis,name,{enumerable:true,configurable:true,get(){return op('scroll_position')[field];}});
    for(const name of ['scroll','scrollTo','scrollBy'])define(globalThis,name,{enumerable:true,configurable:true,writable:true,value:function(...args){return scrollCall(this,args,name==='scrollBy',false);}});
    define(Document.prototype,'scrollingElement',{enumerable:true,configurable:true,get(){if(key(this)!==0)throw new TypeError('Illegal Document receiver');return document.documentElement;}});
    define(globalThis,'innerWidth',{configurable:true,enumerable:true,get(){return op('viewport').width;}});
    define(globalThis,'innerHeight',{configurable:true,enumerable:true,get(){return op('viewport').height;}});
    define(globalThis,'devicePixelRatio',{configurable:true,enumerable:true,get(){return 1;}});
    function mediaChanged(){
        const count=mediaListCount;
        for(let i=0;i<count;i++){
            const m=mget(mediaLists,i),d=mediaData(m),next=op('media_matches',0,d.query);
            if(next!==d.last){d.last=next;apply(dispatch,m,[new MediaQueryListEvent('change',{__proto__:null,media:d.media,matches:next})]);}
        }
    }

    const document=wrap(0);
    const dispatch=EventTarget.prototype.dispatchEvent;
    let focusSerial=0;
    function focusElement(node,sequential=false){
        const id=node===null?null:key(node);if(id!==null&&!op('focusable',id))return;
        const previous=op('focused');if(previous===id)return;
        const serial=++focusSerial;
        const changed=previous!==null&&op('commit_control',previous);op('set_focus',0,'clear');
        if(changed)apply(dispatch,wrap(previous),[new Event('change',{bubbles:true})]);
        const fire=(target,type,related,bubbles)=>{
            apply(dispatch,target,[new FocusEvent(type,{__proto__:null,view:windowGlobal,relatedTarget:related,bubbles,composed:true})]);
        };
        if(previous!==null){const old=wrap(previous);fire(old,'blur',node,false);fire(old,'focusout',node,true);}
        if(serial!==focusSerial||id===null||!op('focusable',id))return;
        op('set_focus',id);const selected=sequential&&op('select_all',id);fire(node,'focus',wrap(previous),false);
        if(serial===focusSerial&&op('focused')===id){fire(node,'focusin',wrap(previous),true);if(selected&&op('focused')===id)selectionChanged(id,true);}
    }
    const activating=new WeakMap();
    function activate(node,point=null){
        const id=key(node);if(!op('action_available',id)||get(activating,node))return;put(activating,node,true);
        try{
            if(point){
                const focus=op('point_focus_target',id);
                if(focus!==null)focusElement(wrap(focus));
                if(!op('action_available',id)||op('navigation_pending'))return;
            }
            const plan=op('event_path',id,'activation');
            const defaultId=plan.default_target??id, defaultNode=wrap(defaultId);
            const label=plan.default_target===null?op('activation_label',id):null;
            const check=op('activation_check',defaultId);
            const event=point?new MouseEvent('click',{bubbles:true,cancelable:true,composed:true,view:windowGlobal,detail:1,clientX:point.x,clientY:point.y,screenX:0,screenY:0,button:0,buttons:0,relatedTarget:null,ctrlKey:false,shiftKey:false,altKey:false,metaKey:false}):new Event('click',{bubbles:true,cancelable:true,composed:true});
            eventState(event).preparedPath=plan.path;
            if(point){const data=slot(mouseEvents,event);data.offsetX=point.offsetX;data.offsetY=point.offsetY;data.nativeOffsets=true;}
            if(!apply(dispatch,node,[event])){if(check!==null)op('activation_restore',defaultId,check);return;}
            if(check!==null&&op('info',defaultId).connected){
                apply(dispatch,defaultNode,[new Event('input',{bubbles:true,composed:true})]);
                apply(dispatch,defaultNode,[new Event('change',{bubbles:true})]);
            }
            if(!op('action_available',defaultId)||op('navigation_pending'))return;
            if(label!==null&&op('action_available',label)){
                const control=op('label_control',label);
                if(control!==null&&op('action_available',control)){
                    const target=wrap(control);if(op('focusable',control))focusElement(target);
                    if(!op('navigation_pending')&&op('action_available',control))activate(target);
                }
                return;
            }
            const state=op('info',defaultId);if(state.namespace!=='http://www.w3.org/1999/xhtml')return;
            if(state.local==='a')op('navigate_html',defaultId);
            else if(state.local==='button'||state.local==='input'){
                const form=wrap(op('form_owner',defaultId));if(form===null)return;
                if(op('submit_button',defaultId))submitForm(form,defaultNode);
                else if(op('input_type',defaultId)==='reset')resetForm(form);
            }
        }finally{put(activating,node,false);}
    }
    function pressKey(node,value,focused=false,mask=0){
        const id=key(node);if(!focused)focusElement(node);if((!focused&&op('focused')!==id)||(id!==0&&!op('action_available',id)))return;
        const code=value===' '?'Space':/^[a-zA-Z]$/.test(value)?'Key'+value.toUpperCase():/^[0-9]$/.test(value)?'Digit'+value:value.length===1||value.length===2?'':value,keyCode=({Tab:9,Enter:13,Escape:27,' ':32,ArrowLeft:37,ArrowUp:38,ArrowRight:39,ArrowDown:40,Home:36,End:35,PageUp:33,PageDown:34,Backspace:8,Delete:46})[value]??(code.startsWith('Key')||code.startsWith('Digit')?value.toUpperCase().charCodeAt(0):0);
        const options={__proto__:null,key:value,code,keyCode,bubbles:true,cancelable:true,composed:true,view:globalThis,shiftKey:!!(mask&1),ctrlKey:!!(mask&2),altKey:!!(mask&4),metaKey:!!(mask&8)};
        const down=new KeyboardEvent('keydown',options);
        const allowed=apply(dispatch,node,[down]);
        const current=()=>!op('navigation_pending')&&op('focused')===id&&op('focusable',id)&&op('action_available',id);
        if(allowed&&value==='Tab'&&!(mask&14)&&!op('navigation_pending')){
            const next=op('focus_next',0,mask&1?'backward':'forward');focusElement(wrap(next),true);
        }
        if(allowed&&current()&&!(mask&14)&&value!=='Tab'){
            const plan=op('edit_plan',id,value);
            if(plan!==null){
                const before=new InputEvent('beforeinput',{bubbles:true,cancelable:true,composed:true,view:globalThis,inputType:plan.input_type,data:plan.data});
                if(apply(dispatch,node,[before])&&current()){
                    const changed=op('edit_key',id,value);
                    if(changed.selection_changed)selectionChanged(id);
                    if(changed.changed)apply(dispatch,node,[new InputEvent('input',{bubbles:true,composed:true,view:globalThis,inputType:plan.input_type,data:plan.data})]);
                }
            }else if(op('move_caret',id,value,mask&1?'extend':''))selectionChanged(id,true);
        }
        if(allowed&&current()&&(mask&8)&&!(mask&6)&&(value==='a'||value==='A')&&op('select_all',id))selectionChanged(id,true);
        if(allowed&&value==='Enter'&&!(mask&14)&&current()){
            if(op('key_activation',id,value))activate(node);
            else {const target=op('implicit_submit',id);if(target!==null){if(op('info',target).local==='form')submitForm(wrap(target));else activate(wrap(target));}}
        }
        // Keyup targets the focused node after keydown/default handlers, without
        // granting a default action to a different page-selected element.
        if(op('navigation_pending'))return;
        const upTarget=wrap(op('active_element'))??document;
        const up=new KeyboardEvent('keyup',options);
        const upAllowed=apply(dispatch,upTarget,[up]);
        if(allowed&&upAllowed&&value===' '&&!(mask&14)&&current()&&op('key_activation',id,value))activate(node);
    }
    const textIterator=String.prototype[Symbol.iterator],textNext=Object.getPrototypeOf(apply(textIterator,'',[])).next;
    function typeText(node,text){const id=key(node);focusElement(node);const iterator=apply(textIterator,text,[]);while(true){const next=apply(textNext,iterator,[]);if(next.done||op('navigation_pending')||op('focused')!==id||!op('editable',id))break;pressKey(node,next.value==='\n'?'Enter':next.value,true);}}
    function selectText(node,value){const id=key(node);focusElement(node);if(op('navigation_pending')||op('focused')!==id||!op('focusable',id))return;const range=parse(value);selectRange(node,range.start,range.end,range.direction);}
    globalThis.__rook_form_entries=value=>get(formDataSlots,value)?encodeEntries(value):null;
    const popStates=new WeakMap(),hashChanges=new WeakMap();
    class PopStateEvent extends Event {
        constructor(type,init={}){if(!arguments.length)throw new TypeError('Event type required');init??={};type=`${type}`;const bubbles=!!init.bubbles,cancelable=!!init.cancelable,composed=!!init.composed,state=init.state??null;super(type,{__proto__:null,bubbles,cancelable,composed});put(popStates,this,state);}
        get state(){if(!has(popStates,this))throw new TypeError('Illegal PopStateEvent receiver');return get(popStates,this);}
    }
    class HashChangeEvent extends Event {
        constructor(type,init={}){if(!arguments.length)throw new TypeError('Event type required');init??={};type=`${type}`;const bubbles=!!init.bubbles,cancelable=!!init.cancelable,composed=!!init.composed,rawOld=init.oldURL,rawNew=init.newURL,oldURL=rawOld===undefined?'':`${rawOld}`,newURL=rawNew===undefined?'':`${rawNew}`;super(type,{__proto__:null,bubbles,cancelable,composed});put(hashChanges,this,{__proto__:null,oldURL,newURL});}
        get oldURL(){return slot(hashChanges,this).oldURL;}
        get newURL(){return slot(hashChanges,this).newURL;}
    }
    const messageEvents=new WeakMap(),frameWindowBrand=new WeakMap(),frameWindows=new Map();
    const emptyPorts=Object.freeze([]);
    const cloneProto=Object.getPrototypeOf,cloneKeys=Object.keys,cloneArray=globalThis.Array,cloneIsArray=Array.isArray;
    const cloneDate=globalThis.Date,cloneDateTime=Date.prototype.getTime,cloneRegExp=globalThis.RegExp;
    const cloneSource=Object.getOwnPropertyDescriptor(RegExp.prototype,'source').get;
    const cloneFlagNames=['hasIndices','global','ignoreCase','multiline','dotAll','unicode','unicodeSets','sticky'];
    const cloneFlagGetters=cloneFlagNames.map(name=>Object.getOwnPropertyDescriptor(RegExp.prototype,name)?.get);
    const cloneSetForEach=Set.prototype.forEach,cloneMapForEach=Map.prototype.forEach;
    const cloneBuffer=globalThis.ArrayBuffer,cloneBytes=globalThis.Uint8Array,cloneBigint=globalThis.BigInt;
    const cloneFinite=Number.isFinite,cloneNan=Number.isNaN,cloneIs=Object.is;
    const cloneViewNames=['DataView','Int8Array','Uint8Array','Uint8ClampedArray','Int16Array','Uint16Array','Float16Array',
        'Int32Array','Uint32Array','Float32Array','Float64Array','BigInt64Array','BigUint64Array'];
    const cloneViewClasses=cCreate(null),cloneViewPrototypes=new Map();
    for(const name of cloneViewNames)if(typeof globalThis[name]==='function'){
        cloneViewClasses[name]=globalThis[name];mset(cloneViewPrototypes,globalThis[name].prototype,name);
    }
    const cloneViewGetters=proto=>[
        Object.getOwnPropertyDescriptor(proto,'buffer').get,Object.getOwnPropertyDescriptor(proto,'byteOffset').get,
        Object.getOwnPropertyDescriptor(proto,proto===DataView.prototype?'byteLength':'length').get
    ];
    const cloneTypedGet=cloneViewGetters(cloneProto(Uint8Array.prototype)),cloneDataViewGet=cloneViewGetters(DataView.prototype);
    const cloneNullArray=array=>{cSetProto(array,null);return array;};
    const cloneList=()=>cloneNullArray([]);
    const cloneAtom=(kind,value)=>({__proto__:null,kind,value});
    const cloneWellFormed=String.prototype.isWellFormed,cloneCodeUnit=String.prototype.charCodeAt;
    const cloneFromCodeUnits=String.fromCharCode;
    const encodeMessageString=value=>{
        if(apply(cloneWellFormed,value,[]))return value;
        const units=cloneList();
        for(let i=0;i<value.length;i++)units[i]=apply(cloneCodeUnit,value,[i]);
        return units;
    };
    function encodeFrameGraph(value){
        const seen=new Map(),nodes=cloneList();
        const encode=value=>{
            if(value===null)return cloneAtom('null');
            if(value===undefined)return cloneAtom('undefined');
            if(typeof value==='boolean')return cloneAtom(value?'true':'false');
            if(typeof value==='string'){
                const text=encodeMessageString(value);
                return cloneAtom(typeof text==='string'?'string':'utf16',text);
            }
            if(typeof value==='bigint')return cloneAtom('bigint',String(value));
            if(typeof value==='number'){
                if(cloneFinite(value))return cloneIs(value,-0)?cloneAtom('negative_zero'):cloneAtom('number',value);
                return cloneAtom(cloneNan(value)?'nan':value>0?'infinity':'negative_infinity');
            }
            if(typeof value!=='object')throw new DOMException('Unsupported message data','DataCloneError');
            if(mhas(seen,value))return cloneAtom('ref',mget(seen,value));
            const index=nodes.length;
            if(index>=256)throw new DOMException('postMessage graph node limit exceeded','QuotaExceededError');
            mset(seen,value,index);nodes[index]=null;
            const proto=cloneProto(value);
            const view=mget(cloneViewPrototypes,proto);
            if(view){
                const get=view==='DataView'?cloneDataViewGet:cloneTypedGet;
                const buffer=encode(apply(get[0],value,[])).value;
                nodes[index]={__proto__:null,kind:'view',name:view,buffer,offset:apply(get[1],value,[]),length:apply(get[2],value,[])};
            }else if(proto===cloneBuffer.prototype){
                const bytes=cloneList(),view=new cloneBytes(value);
                const length=apply(cloneTypedGet[2],view,[]);
                for(let i=0;i<length;i++)bytes[i]=view[i];
                nodes[index]={__proto__:null,kind:'buffer',bytes};
            }else if(proto===Map.prototype||proto===Set.prototype){
                const entries=cloneList(),isMap=proto===Map.prototype;
                if(isMap)apply(cloneMapForEach,value,[(value,key)=>{entries[entries.length]=cloneNullArray([encode(key),encode(value)]);}]);
                else apply(cloneSetForEach,value,[value=>{entries[entries.length]=encode(value);}]);
                nodes[index]={__proto__:null,kind:isMap?'map':'set',entries};
            }else if(proto===cloneDate.prototype){
                const time=apply(cloneDateTime,value,[]);
                nodes[index]={__proto__:null,kind:'date',time:cloneFinite(time)?time:null};
            }else if(proto===cloneRegExp.prototype){
                let flags='';for(let i=0;i<cloneFlagGetters.length;i++)if(cloneFlagGetters[i]&&apply(cloneFlagGetters[i],value,[]))flags+='dgimsuvy'[i];
                nodes[index]={__proto__:null,kind:'regexp',source:apply(cloneSource,value,[]),flags};
            }else if(cloneIsArray(value)||proto===Object.prototype||proto===null){
                const props=cloneList(),keys=cloneKeys(value),array=cloneIsArray(value);
                if(array&&value.length>4096)throw new DOMException('postMessage array length limit exceeded','QuotaExceededError');
                for(let i=0;i<keys.length;i++)props[i]=cloneNullArray([encodeMessageString(keys[i]),encode(value[keys[i]])]);
                nodes[index]=array?{__proto__:null,kind:'array',length:value.length,props}:{__proto__:null,kind:'object',props};
            }else throw new DOMException('Unsupported message data','DataCloneError');
            return cloneAtom('ref',index);
        };
        return stringify({__proto__:null,root:encode(value),nodes});
    }
    function decodeFrameGraph(data){
        const {root,nodes}=parse(data),values=cloneList();
        const decode=atom=>{
            switch(atom.kind){
                case 'null':return null;
                case 'undefined':return undefined;
                case 'true':return true;
                case 'false':return false;
                case 'negative_zero':return -0;
                case 'nan':return 0/0;
                case 'infinity':return 1/0;
                case 'negative_infinity':return -1/0;
                case 'bigint':return cloneBigint(atom.value);
                case 'utf16':return apply(cloneFromCodeUnits,undefined,atom.value);
                case 'ref':return values[atom.value];
                default:return atom.value;
            }
        };
        for(let i=0;i<nodes.length;i++){
            const node=nodes[i];
            switch(node.kind){
                case 'object':values[i]={};break;
                case 'array':values[i]=new cloneArray(node.length);break;
                case 'map':values[i]=new Map();break;
                case 'set':values[i]=new Set();break;
                case 'date':values[i]=new cloneDate(node.time===null?0/0:node.time);break;
                case 'regexp':values[i]=new cloneRegExp(node.source,node.flags);break;
                case 'buffer':{
                    const view=new cloneBytes(node.bytes.length);
                    for(let j=0;j<node.bytes.length;j++)view[j]=node.bytes[j];
                    values[i]=apply(cloneTypedGet[0],view,[]);break;
                }
            }
        }
        for(let i=0;i<nodes.length;i++){
            const node=nodes[i];
            if(node.kind==='view')values[i]=new cloneViewClasses[node.name](values[node.buffer],node.offset,node.length);
        }
        for(let i=0;i<nodes.length;i++){
            const node=nodes[i],value=values[i];
            if(node.kind==='object'||node.kind==='array')for(let j=0;j<node.props.length;j++){
                const entry=node.props[j];
                const key=typeof entry[0]==='string'?entry[0]:apply(cloneFromCodeUnits,undefined,entry[0]);
                define(value,key,{__proto__:null,value:decode(entry[1]),writable:true,enumerable:true,configurable:true});
            }else if(node.kind==='set')for(let j=0;j<node.entries.length;j++)apply(originalSetAdd,value,[decode(node.entries[j])]);
            else if(node.kind==='map')for(let j=0;j<node.entries.length;j++){
                const entry=node.entries[j];mset(value,decode(entry[0]),decode(entry[1]));
            }
        }
        return decode(root);
    }
    class MessageEvent extends Event {
        constructor(type,init={}){
            if(!arguments.length)throw new TypeError('Event type required');
            init??={};super(type,init);
            const source=init.source??null;
            if(source!==null&&source!==windowGlobal&&!has(frameWindowBrand,source))throw new TypeError('Invalid MessageEvent source');
            if(init.ports!=null){for(const port of init.ports)throw new TypeError('MessagePort is unavailable');}
            put(messageEvents,this,{__proto__:null,data:'data' in Object(init)?init.data:null,
                origin:String(init.origin??''),lastEventId:String(init.lastEventId??''),source});
        }
        get data(){return slot(messageEvents,this).data;}
        get origin(){return slot(messageEvents,this).origin;}
        get lastEventId(){return slot(messageEvents,this).lastEventId;}
        get source(){return slot(messageEvents,this).source;}
        get ports(){slot(messageEvents,this);return emptyPorts;}
    }
    define(MessageEvent.prototype,Symbol.toStringTag,{value:'MessageEvent',configurable:true});
    function sendWindow(peer,id,args){
        if(args.length===0)throw new TypeError('postMessage requires a message');
        const options=args[1];
        let origin='/',transfer;
        if(options===undefined||options===null||typeof options==='object'||typeof options==='function'){
            const targetOrigin=options?.targetOrigin;if(targetOrigin!==undefined)origin=`${targetOrigin}`;
            transfer=options?.transfer;
        }else{origin=`${options}`;transfer=args[2];}
        if(transfer!==undefined){for(const item of transfer)throw new DOMException('Transferables are unavailable','DataCloneError');}
        const ticket=op('frame_message_prepare',id,peer,origin,undefined,cloneHost);
        if(ticket===undefined)return;
        const cloned=op('frame_message_clone',0,'','',args[0],cloneHost);
        op('frame_message_send',0,ticket,'',encodeFrameGraph(cloned),cloneHost);
    }
    const remotePost=function(...args){
        const peer=get(frameWindowBrand,this);
        if(peer===undefined)throw new TypeError('Illegal Window receiver');
        sendWindow(peer.kind,peer.id,args);
    };
    const topWindow=()=>{
        const depth=op('frame_message_depth');
        return depth===0?windowGlobal:messageWindow('ancestor',depth);
    };
    const messageWindow=(kind,id)=>{
        const key=kind+':'+id;
        if(mhas(frameWindows,key))return mget(frameWindows,key);
        const remote=cCreate(null);
        define(remote,'postMessage',{value:remotePost,enumerable:true});
        define(remote,'window',{value:remote});
        define(remote,'self',{value:remote});
        define(remote,'frames',{value:remote});
        define(remote,'top',{get:topWindow});
        if(kind==='child')define(remote,'parent',{get(){return windowGlobal;}});
        if(kind==='ancestor')define(remote,'parent',{get(){
            const depth=op('frame_message_depth');
            return messageWindow('ancestor',id<depth?id+1:id);
        }});
        define(remote,'document',{get(){throw new DOMException('Frame documents are isolated','SecurityError');}});
        put(frameWindowBrand,remote,{__proto__:null,kind,id});
        mset(frameWindows,key,remote);return remote;
    };
    const indexedWindow=key=>{
        if(!collectionIndex(key))return undefined;
        const node=op('frame_window_at',0,key);
        return node===undefined?undefined:messageWindow('child',node);
    };
    const installWindowIndices=()=>{
        const inherited=cCreate(cProto(windowGlobal));
        const indexed=new CollectionProxy(inherited,{
            get(target,key,receiver){return indexedWindow(key)??cGet(target,key,receiver);},
            has(target,key){return indexedWindow(key)!==undefined||cHas(target,key);},
            set(target,key,value,receiver){return indexedWindow(key)===undefined&&cSet(target,key,value,receiver);},
        });
        if(!cSetProto(windowGlobal,indexed))throw new TypeError('Unable to install window indices');
    };
    define(globalThis,'parent',{configurable:true,enumerable:true,get(){
        return op('frame_message_depth')>0?messageWindow('ancestor',1):windowGlobal;
    }});
    define(globalThis,'top',{enumerable:true,get:topWindow});
    define(globalThis,'frames',{configurable:true,enumerable:true,get(){return windowGlobal;}});
    define(globalThis,'length',{configurable:true,enumerable:true,get(){return op('frame_window_count');}});
    define(globalThis,'postMessage',{configurable:true,enumerable:true,writable:true,value:function(...args){
        if(this!=null&&this!==globalThis)throw new TypeError('Illegal Window receiver');sendWindow('local',0,args);
    }});
    define(globalThis,'MessageEvent',{configurable:true,writable:true,value:MessageEvent});
    const receiveFrameMessage=(id,value)=>{
        const delivery=parse(value),source=delivery.peer==='local'?windowGlobal:messageWindow(delivery.peer,id);
        let data,type='message';
        try{data=decodeFrameGraph(delivery.data);}catch(error){data=null;type='messageerror';}
        apply(dispatch,windowGlobal,[new MessageEvent(type,{__proto__:null,data,origin:delivery.origin,source}),trustedDispatch]);
    };
    let historyState=null,historyFetchBrand=null;
    globalThis.__rook_set_history_fetch_brand=check=>{if(historyFetchBrand!==null||typeof check!=='function')throw new TypeError('Invalid history brand binding');historyFetchBrand=check;};
    const cloneHost=(value,errorName)=>errorName!==undefined?new DOMException(value,errorName):value===windowGlobal||value===location||value===history||value===implementation||has(ids,value)||has(targets,value)||has(events,value)||has(frameWindowBrand,value)||has(collectionSlots,value)||has(storageSlots,value)||has(styleSlots,value)||has(canvasContexts,value)||has(contextCanvases,value)||has(metricSlots,value)||has(formDataSlots,value)||has(animated,value)||has(rectSlots,value)||has(rectLists,value)||has(intersectionSlots,value)||has(intersectionEntrySlots,value)||has(mediaSlots,value)||has(exceptionSlots,value)||has(implementationSlots,value)||(historyFetchBrand!==null&&historyFetchBrand(value));
    const historyIndexOf=String.prototype.indexOf,historySlice=String.prototype.slice;
    const hashPart=url=>{const i=apply(historyIndexOf,url,['#']);return i<0?null:apply(historySlice,url,[i+1]);};
    const fireHash=record=>{if(hashPart(record.old_url)!==hashPart(record.url))apply(dispatch,windowGlobal,[new HashChangeEvent('hashchange',{__proto__:null,oldURL:record.old_url,newURL:record.url})]);};
    historyNavigation=record=>{if(!record.changed)return;historyState=null;schedule(()=>fireHash(record),0,false,[]);};
    const historyReceiver=receiver=>{if(receiver!==history)throw new TypeError('Illegal History receiver');};
    const historyUpdate=(receiver,replace,args)=>{historyReceiver(receiver);if(args.length<2)throw new TypeError('History state and unused argument required');const unused=`${args[1]}`,url=args[2]==null?'':`${args[2]}`;historyState=op(replace?'history_replace':'history_push',0,url,'',args[0],cloneHost);};
    const historyGo=(receiver,delta)=>{historyReceiver(receiver);delta=delta|0;if(delta===0){op('navigate',0,op('url'),'reload');return;}schedule(()=>{const entry=op('history_go',0,String(delta),'',undefined,cloneHost);if(entry===null)return;historyState=entry.state;apply(dispatch,windowGlobal,[new PopStateEvent('popstate',{__proto__:null,state:historyState})]);if(!op('navigation_pending')&&op('url')===entry.url&&op('history_restoration')==='auto')op('scroll_to',0,String(entry.scroll_x),String(entry.scroll_y));fireHash(entry);},0,false,[]);};
    class History {
        constructor(){throw new TypeError('Illegal constructor');}
        get length(){historyReceiver(this);return op('history_length');}
        get state(){historyReceiver(this);return historyState;}
        get scrollRestoration(){historyReceiver(this);return op('history_restoration');}
        set scrollRestoration(value){historyReceiver(this);value=`${value}`;if(value!=='auto'&&value!=='manual')return;op('history_restoration',0,value);}
        pushState(data,unused,...url){historyUpdate(this,false,arguments);}
        replaceState(data,unused,...url){historyUpdate(this,true,arguments);}
        go(delta=0){historyGo(this,delta);}
        back(){historyGo(this,-1);}
        forward(){historyGo(this,1);}
    }
    const history=Object.create(History.prototype);
    for(const name of ['length','state','scrollRestoration','pushState','replaceState','go','back','forward'])define(History.prototype,name,{...cDescriptor(History.prototype,name),enumerable:true});
    for(const [cls,names] of [[PopStateEvent,['state']],[HashChangeEvent,['oldURL','newURL']]])for(const name of names)define(cls.prototype,name,{...cDescriptor(cls.prototype,name),enumerable:true});
    class Location {constructor(){throw new TypeError('Illegal constructor');}}
    const location=Object.create(Location.prototype),locationReceiver=receiver=>{if(receiver!==location)throw new TypeError('Illegal Location receiver');};
    for(const name of ['href','origin','protocol','host','hostname','port','pathname','search','hash']){
        const d={enumerable:true,configurable:false,get(){locationReceiver(this);return name==='href'?op('url'):op('location_get',0,name);}};
        if(name!=='origin')d.set=function(value){locationReceiver(this);value=`${value}`;if(name==='href')op('navigate',0,value);else op('location_set',0,name,value);};
        define(location,name,d);
    }
    for(const [name,method] of [['assign',function assign(url){locationReceiver(this);if(!arguments.length)throw new TypeError('URL required');op('navigate',0,`${url}`);}],['replace',function replace(url){locationReceiver(this);if(!arguments.length)throw new TypeError('URL required');op('navigate',0,`${url}`,'replace');}],['reload',function reload(){locationReceiver(this);op('navigate',0,op('url'),'reload');}],['toString',function toString(){locationReceiver(this);return op('url');}]])define(location,name,{value:method,enumerable:true});
    // --- ResizeObserver (backed by native rook-layout geometry) ---
    const resizeObserverSlots=new WeakMap(),resizeEntrySlots=new WeakMap(),activeResizeObservers=new Set();
    class ResizeObserverEntry {
        constructor(key,target,contentRect,borderBox,contentBox){
            if(key!==secret)throw new TypeError('Illegal constructor');
            put(resizeEntrySlots,this,{__proto__:null,target,contentRect,borderBoxSize:[borderBox],contentBoxSize:[contentBox],devicePixelContentBoxSize:[contentBox]});
        }
        get target(){const s=get(resizeEntrySlots,this);if(!s)throw new TypeError('Illegal ResizeObserverEntry receiver');return s.target;}
        get contentRect(){const s=get(resizeEntrySlots,this);if(!s)throw new TypeError('Illegal ResizeObserverEntry receiver');return s.contentRect;}
        get borderBoxSize(){const s=get(resizeEntrySlots,this);if(!s)throw new TypeError('Illegal ResizeObserverEntry receiver');return s.borderBoxSize;}
        get contentBoxSize(){const s=get(resizeEntrySlots,this);if(!s)throw new TypeError('Illegal ResizeObserverEntry receiver');return s.contentBoxSize;}
        get devicePixelContentBoxSize(){const s=get(resizeEntrySlots,this);if(!s)throw new TypeError('Illegal ResizeObserverEntry receiver');return s.devicePixelContentBoxSize;}
    }
    const measureResizeTarget=el=>{
        const nid=key(el);
        const br=op('geometry_bounds',nid)||{x:0,y:0,width:0,height:0};
        const cr=op('geometry_content',nid)||br;
        const rect=rectFromNative({x:cr.x??0,y:cr.y??0,width:cr.width??0,height:cr.height??0});
        const borderBox={inlineSize:br.width??0,blockSize:br.height??0};
        const contentBox={inlineSize:cr.width??0,blockSize:cr.height??0};
        return {rect,borderBox,contentBox,sig:`${br.width??0},${br.height??0},${cr.width??0},${cr.height??0}`};
    };
    const flushResizeObserver=observer=>{
        const state=get(resizeObserverSlots,observer);
        if(!state||!state.targets.size)return;
        const entries=[];
        for(const [target,prev] of state.targets){
            let m;
            try{m=measureResizeTarget(target);}catch{continue;}
            if(prev===null||prev!==m.sig){
                state.targets.set(target,m.sig);
                entries.push(new ResizeObserverEntry(secret,target,m.rect,m.borderBox,m.contentBox));
            }
        }
        if(entries.length){
            try{apply(state.callback,observer,[entries,observer]);}catch(error){reportTaskError(error);}
        }
    };
    const notifyResizeObservers=()=>{for(const observer of activeResizeObservers)flushResizeObserver(observer);};
    class ResizeObserver {
        constructor(callback){
            if(typeof callback!=='function')throw new TypeError('ResizeObserver callback must be a function');
            put(resizeObserverSlots,this,{__proto__:null,callback,targets:new Map()});
        }
        observe(target){
            const state=get(resizeObserverSlots,this);
            if(!state)throw new TypeError('Illegal ResizeObserver receiver');
            if(!has(ids,target)||op('info',key(target)).type!==1)throw new TypeError('ResizeObserver target must be an Element');
            if(state.targets.size>=128&&!state.targets.has(target))throw new RangeError('ResizeObserver target limit exceeded');
            state.targets.set(target,null);
            activeResizeObservers.add(this);
            const selfObs=this;
            enqueueMicrotask(()=>flushResizeObserver(selfObs));
        }
        unobserve(target){
            const state=get(resizeObserverSlots,this);
            if(!state)throw new TypeError('Illegal ResizeObserver receiver');
            state.targets.delete(target);
            if(!state.targets.size)activeResizeObservers.delete(this);
        }
        disconnect(){
            const state=get(resizeObserverSlots,this);
            if(!state)throw new TypeError('Illegal ResizeObserver receiver');
            state.targets.clear();
            activeResizeObservers.delete(this);
        }
    }
    // --- TextEncoder / TextDecoder / atob / btoa / crypto ---
    class TextEncoder {
        get encoding(){return 'utf-8';}
        encode(input=''){
            const s=`${input}`,out=[];
            for(let i=0;i<s.length;i++){
                let cp=s.charCodeAt(i);
                if(cp>=0xd800&&cp<=0xdbff&&i+1<s.length){
                    const lo=s.charCodeAt(i+1);
                    if(lo>=0xdc00&&lo<=0xdfff){cp=0x10000+((cp-0xd800)<<10)+(lo-0xdc00);i++;}
                    else cp=0xfffd;
                }else if(cp>=0xdc00&&cp<=0xdfff){cp=0xfffd;}
                if(cp<0x80){out.push(cp);}
                else if(cp<0x800){out.push(0xc0|(cp>>6),0x80|(cp&0x3f));}
                else if(cp<0x10000){out.push(0xe0|(cp>>12),0x80|((cp>>6)&0x3f),0x80|(cp&0x3f));}
                else{out.push(0xf0|(cp>>18),0x80|((cp>>12)&0x3f),0x80|((cp>>6)&0x3f),0x80|(cp&0x3f));}
            }
            return new Uint8Array(out);
        }
        encodeInto(source,destination){
            const bytes=this.encode(source);
            const written=Math.min(bytes.length,destination.length);
            for(let i=0;i<written;i++)destination[i]=bytes[i];
            return {read:source.length,written};
        }
    }
    class TextDecoder {
        constructor(label='utf-8',options={}){
            const norm=`${label}`.trim().toLowerCase();
            if(norm!=='utf-8'&&norm!=='utf8'&&norm!=='unicode-1-1-utf-8')throw new RangeError('Unsupported TextDecoder encoding: '+label);
            this._fatal=Boolean(options?.fatal);
            this._ignoreBOM=Boolean(options?.ignoreBOM);
        }
        get encoding(){return 'utf-8';}
        get fatal(){return this._fatal;}
        get ignoreBOM(){return this._ignoreBOM;}
        decode(input=undefined){
            if(input===undefined||input===null)return '';
            const bytes=input instanceof Uint8Array?input:ArrayBuffer.isView(input)?new Uint8Array(input.buffer,input.byteOffset,input.byteLength):new Uint8Array(input);
            let i=0,out='';
            if(!this._ignoreBOM&&bytes.length>=3&&bytes[0]===0xef&&bytes[1]===0xbb&&bytes[2]===0xbf)i=3;
            while(i<bytes.length){
                const b0=bytes[i++];
                if(b0<0x80){out+=String.fromCharCode(b0);}
                else if((b0&0xe0)===0xc0&&i<bytes.length){
                    const b1=bytes[i++];
                    if((b1&0xc0)!==0x80){if(this._fatal)throw new TypeError('Invalid UTF-8');out+='\ufffd';continue;}
                    const cp=((b0&0x1f)<<6)|(b1&0x3f);
                    if(cp<0x80){if(this._fatal)throw new TypeError('Invalid UTF-8');out+='\ufffd';}else out+=String.fromCharCode(cp);
                }else if((b0&0xf0)===0xe0&&i+1<bytes.length){
                    const b1=bytes[i++],b2=bytes[i++];
                    if((b1&0xc0)!==0x80||(b2&0xc0)!==0x80){if(this._fatal)throw new TypeError('Invalid UTF-8');out+='\ufffd';continue;}
                    const cp=((b0&0x0f)<<12)|((b1&0x3f)<<6)|(b2&0x3f);
                    if(cp<0x800||(cp>=0xd800&&cp<=0xdfff)){if(this._fatal)throw new TypeError('Invalid UTF-8');out+='\ufffd';}else out+=String.fromCharCode(cp);
                }else if((b0&0xf8)===0xf0&&i+2<bytes.length){
                    const b1=bytes[i++],b2=bytes[i++],b3=bytes[i++];
                    if((b1&0xc0)!==0x80||(b2&0xc0)!==0x80||(b3&0xc0)!==0x80){if(this._fatal)throw new TypeError('Invalid UTF-8');out+='\ufffd';continue;}
                    const cp=((b0&0x07)<<18)|((b1&0x3f)<<12)|((b2&0x3f)<<6)|(b3&0x3f);
                    if(cp<0x10000||cp>0x10ffff){if(this._fatal)throw new TypeError('Invalid UTF-8');out+='\ufffd';}
                    else{const u=cp-0x10000;out+=String.fromCharCode(0xd800|(u>>10),0xdc00|(u&0x3ff));}
                }else{if(this._fatal)throw new TypeError('Invalid UTF-8');out+='\ufffd';}
            }
            return out;
        }
    }
    const b64Chars='ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
    const btoa=data=>{
        const s=`${data}`;let out='';
        for(let i=0;i<s.length;i+=3){
            const c0=s.charCodeAt(i),c1=i+1<s.length?s.charCodeAt(i+1):0,c2=i+2<s.length?s.charCodeAt(i+2):0;
            if(c0>255||c1>255||c2>255)throw new DOMException('InvalidCharacterError: string contains non-Latin1 character','InvalidCharacterError');
            const n=(c0<<16)|(c1<<8)|c2;
            out+=b64Chars[(n>>18)&63]+b64Chars[(n>>12)&63]+(i+1<s.length?b64Chars[(n>>6)&63]:'=')+(i+2<s.length?b64Chars[n&63]:'=');
        }
        return out;
    };
    const atob=encoded=>{
        const s=`${encoded}`.replace(/[\t\n\f\r ]+/g,'');
        if(s.length%4===1)throw new DOMException('InvalidCharacterError: invalid base64 length','InvalidCharacterError');
        const clean=s.replace(/=+$/,'');let out='',buf=0,bits=0;
        for(let i=0;i<clean.length;i++){
            const idx=b64Chars.indexOf(clean[i]);
            if(idx<0)throw new DOMException('InvalidCharacterError: invalid base64 character','InvalidCharacterError');
            buf=(buf<<6)|idx;bits+=6;
            if(bits>=8){bits-=8;out+=String.fromCharCode((buf>>bits)&255);}
        }
        return out;
    };
    const hexByte=b=>(b<16?'0':'')+b.toString(16);
    const crypto={
        getRandomValues(typedArray){
            if(!ArrayBuffer.isView(typedArray)||typedArray instanceof DataView||typedArray instanceof Float32Array||typedArray instanceof Float64Array)throw new TypeError('crypto.getRandomValues requires an integer TypedArray');
            const len=typedArray.byteLength;
            if(len>65536)throw new DOMException('QuotaExceededError: max 65536 bytes','QuotaExceededError');
            const bytes=op('random_bytes',0,String(len));
            const view=new Uint8Array(typedArray.buffer,typedArray.byteOffset,len);
            for(let i=0;i<len;i++)view[i]=bytes[i];
            return typedArray;
        },
        randomUUID(){
            const b=op('random_bytes',0,'16');
            b[6]=(b[6]&0x0f)|0x40;
            b[8]=(b[8]&0x3f)|0x80;
            return hexByte(b[0])+hexByte(b[1])+hexByte(b[2])+hexByte(b[3])+'-'+hexByte(b[4])+hexByte(b[5])+'-'+hexByte(b[6])+hexByte(b[7])+'-'+hexByte(b[8])+hexByte(b[9])+'-'+hexByte(b[10])+hexByte(b[11])+hexByte(b[12])+hexByte(b[13])+hexByte(b[14])+hexByte(b[15]);
        },
    };
    for(const cls of [ResizeObserver,ResizeObserverEntry,TextEncoder,TextDecoder])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    Object.assign(globalThis,{ResizeObserver,ResizeObserverEntry,TextEncoder,TextDecoder,atob,btoa,crypto});
    for(const cls of [History,Location,PopStateEvent,HashChangeEvent])define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
    Object.assign(globalThis,{History,Location,PopStateEvent,HashChangeEvent});
    for(const cls of [SVGElement,MathMLElement])for(const name of ['focus','blur','tabIndex'])define(cls.prototype,name,Object.getOwnPropertyDescriptor(HTMLElement.prototype,name));
    Object.assign(globalThis,{HTMLAnchorElement,HTMLEmbedElement,HTMLFrameElement,HTMLIFrameElement,HTMLMapElement,HTMLMetaElement,HTMLParamElement,HTMLSlotElement,Storage,StorageEvent,MouseEvent,HTMLImageElement,Image,DOMRect,DOMRectReadOnly,DOMRectList,HTMLCanvasElement,CanvasRenderingContext2D,TextMetrics,Node,CharacterData,Text,Comment,ProcessingInstruction,Element,HTMLElement,SVGElement,MathMLElement,SVGAnimatedString,Document,DocumentType,DOMImplementation,DocumentFragment,ShadowRoot,HTMLTemplateElement,HTMLScriptElement,HTMLLinkElement,DOMException,Event,CustomEvent,UIEvent,FocusEvent,KeyboardEvent,InputEvent,SubmitEvent,FormDataEvent,FormData,NodeList,HTMLCollection,HTMLFormControlsCollection,HTMLOptionsCollection,RadioNodeList,HTMLOptGroupElement,Option,HTMLMeterElement,HTMLProgressElement,HTMLOutputElement,HTMLLabelElement,HTMLFormElement,HTMLFieldSetElement,HTMLObjectElement,HTMLButtonElement,HTMLSelectElement,HTMLOptionElement,HTMLInputElement,HTMLTextAreaElement,EventTarget,document,window:globalThis,self:globalThis,location});
    for(const method of ['addEventListener','removeEventListener','dispatchEvent'])globalThis[method]=EventTarget.prototype[method].bind(globalThis);
    define(globalThis,'history',{enumerable:true,configurable:true,get(){return history;}});
    define(globalThis,'location',{enumerable:true,configurable:false,get(){return location;},set(value){location.href=value;}});
    define(document,'location',{enumerable:true,configurable:false,get(){if(key(this)!==0)throw new TypeError('Illegal Document receiver');return location;},set(value){if(key(this)!==0)throw new TypeError('Illegal Document receiver');location.href=value;}});
    // Return the trusted lifecycle callback to Rust, without leaving a page-
    // callable privileged control function on the global object.
    return (kind,id,value) => {if(kind==='window_indices'){installWindowIndices();return;}if(kind==='hydrate_snapshot'){windowGlobal=globalThis;put(targets,globalThis,true);globalThis.window=globalThis;globalThis.self=globalThis;for(const method of ['addEventListener','removeEventListener','dispatchEvent'])globalThis[method]=EventTarget.prototype[method].bind(globalThis);return;}if(kind==='image_load'||kind==='image_error'||kind==='image_reset'){const node=wrap(id);settleImage(node);if(kind!=='image_reset')apply(dispatch,node,[new Event(kind==='image_load'?'load':'error')]);}else if(kind==='scroll'){finishScroll(id);apply(dispatch,id===0?document:wrap(id),[new Event('scroll',{__proto__:null,bubbles:id===0})]);}else if(kind==='resize'){apply(dispatch,globalThis,[new Event('resize')]);mediaChanged();notifyResizeObservers();}else if(kind==='timer'){fireTimer(id);}else if(kind==='animation_frame'){fireAnimationFrame(id,value);}else if(kind==='intersection'){deliverIntersection(id);}else if(kind==='parsed'){readyState='interactive';}else if(kind==='dom_ready'){apply(dispatch,document,[new Event('DOMContentLoaded',{bubbles:true})]);}else if(kind==='complete'){readyState='complete';apply(dispatch,globalThis,[new Event('load')]);}else if(kind==='frame_message'){receiveFrameMessage(id,value);}else if(kind==='frame_load'){apply(dispatch,wrap(id),[new Event('load',{__proto__:null}),trustedDispatch]);}else if(kind==='script_load'||kind==='script_error'||kind==='style_load'||kind==='style_error'){apply(dispatch,wrap(id),[new Event(kind==='script_load'||kind==='style_load'?'load':'error')]);}else if(kind==='click'){activate(wrap(id));}else if(kind==='click_at'){activate(wrap(id),parse(value));}else if(kind==='focus'){focusElement(wrap(id));}else if(kind==='hover'){const node=wrap(id);apply(dispatch,node,[new MouseEvent('mouseover',{bubbles:true,cancelable:true})]);apply(dispatch,node,[new MouseEvent('mouseenter',{bubbles:false,cancelable:false})]);apply(dispatch,node,[new MouseEvent('mousemove',{bubbles:true,cancelable:true})]);}else if(kind==='select_option'){const node=wrap(id);apply(dispatch,node,[new Event('input',{bubbles:true,composed:true})]);apply(dispatch,node,[new Event('change',{bubbles:true})]);}else if(kind==='press_key'){const options=parse(value);pressKey(wrap(id),options.key,!options.focus,options.modifiers);}else if(kind==='type_text'){typeText(wrap(id),value);}else if(kind==='select_text'){selectText(wrap(id),value);}else if(kind==='fill'){const node=wrap(id);op('set_value',id,value);apply(dispatch,node,[new Event('input',{bubbles:true,composed:true})]);op('commit_control',id);apply(dispatch,node,[new Event('change',{bubbles:true})]);}else throw new Error('Unknown controller command');};
})()
