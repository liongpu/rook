import config from 'config' with {type:'json'};
import {format} from 'format';
const field=document.getElementById('name');
const button=document.getElementById('go');
globalThis.mappedMarker=config.marker;
button.addEventListener('click',()=>{
    const output=document.getElementById('status');
    output.textContent=format(field.value,config.prefix);
    output.setAttribute('data-done','1');
});
button.setAttribute('data-module-ready','1');
