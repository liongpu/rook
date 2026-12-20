trace.push('blocking:'+(document.getElementById('late')===null));
queueMicrotask(()=>trace.push('micro:'+(document.currentScript===null)));
