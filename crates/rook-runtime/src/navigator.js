// Identity/capability subset only. No fake clipboard, service workers or cookies.
(() => {
    'use strict';
    const {Object,Reflect,WeakSet,Array,Symbol,TypeError}=globalThis;
    const apply=Reflect.apply,define=Object.defineProperty,freeze=Object.freeze;
    const add=WeakSet.prototype.add,has=WeakSet.prototype.has,iterate=Array.prototype.values;
    const config=JSON.parse(globalThis.__rook_navigator_config());
    delete globalThis.__rook_navigator_config;
    const secret={},navs=new WeakSet(),plugins=new WeakSet(),mimes=new WeakSet();
    const brand=(set,value)=>{if(!apply(has,set,[value]))throw new TypeError('Illegal invocation');};
    const index=value=>{void (value >>> 0);}; // WebIDL ToNumber, rejects BigInt/Symbol.
    const string=value=>{void `${value}`;}; // DOMString rejects Symbol.
    class Navigator {
        constructor(key){if(key!==secret)throw new TypeError('Illegal constructor');apply(add,navs,[this]);}
        javaEnabled(){brand(navs,this);return false;}
        taintEnabled(){brand(navs,this);return false;}
    }
    class PluginArray {
        constructor(key){if(key!==secret)throw new TypeError('Illegal constructor');apply(add,plugins,[this]);}
        get length(){brand(plugins,this);return 0;}
        item(value){brand(plugins,this);if(!arguments.length)throw new TypeError('1 argument required');index(value);return null;}
        namedItem(value){brand(plugins,this);if(!arguments.length)throw new TypeError('1 argument required');string(value);return null;}
        refresh(){brand(plugins,this);}
        [Symbol.iterator](){brand(plugins,this);return apply(iterate,this,[]);}
    }
    class MimeTypeArray {
        constructor(key){if(key!==secret)throw new TypeError('Illegal constructor');apply(add,mimes,[this]);}
        get length(){brand(mimes,this);return 0;}
        item(value){brand(mimes,this);if(!arguments.length)throw new TypeError('1 argument required');index(value);return null;}
        namedItem(value){brand(mimes,this);if(!arguments.length)throw new TypeError('1 argument required');string(value);return null;}
        [Symbol.iterator](){brand(mimes,this);return apply(iterate,this,[]);}
    }
    const pluginArray=new PluginArray(secret),mimeArray=new MimeTypeArray(secret);
    const languages=freeze([config.language]);
    // Gecko legacy NavigatorID compatibility mode. These mandated historical
    // constants do not identify Rook's engine; userAgent/HTTP UA always say Rook.
    const values={appCodeName:'Mozilla',appName:'Netscape',appVersion:'',product:'Gecko',
        productSub:'20100101',vendor:'',vendorSub:'',oscpu:'',userAgent:config.userAgent,
        platform:config.platform,language:config.language,languages,
        hardwareConcurrency:config.hardwareConcurrency,onLine:true,
        cookieEnabled:false,pdfViewerEnabled:false,webdriver:true,
        plugins:pluginArray,mimeTypes:mimeArray};
    for(const key of Object.keys(values))define(Navigator.prototype,key,{enumerable:true,configurable:true,get(){brand(navs,this);return values[key];}});
    for(const cls of [Navigator,PluginArray,MimeTypeArray]){
        define(cls.prototype,Symbol.toStringTag,{value:cls.name,configurable:true});
        for(const name of Object.getOwnPropertyNames(cls.prototype)){
            if(name!=='constructor')define(cls.prototype,name,{...Object.getOwnPropertyDescriptor(cls.prototype,name),enumerable:true});
        }
        define(globalThis,cls.name,{value:cls,writable:true,configurable:true});
    }
    const navigator=new Navigator(secret),root=globalThis;
    const getter=function(){if(this!=null&&this!==root)throw new TypeError('Illegal invocation');return navigator;};
    define(root,'navigator',{get:getter,enumerable:true,configurable:true});
    define(root,'clientInformation',{get:getter,set(value){define(this??root,'clientInformation',{value,writable:true,enumerable:true,configurable:true});},enumerable:true,configurable:true});
})();
