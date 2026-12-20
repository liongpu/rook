import {count,increment} from './warm-module-store.js';
import {format} from './warm-module-format.js';
const field=document.getElementById('name');
const button=document.getElementById('go');
button.addEventListener('click',()=>{
    increment();
    const output=document.getElementById('status');
    output.textContent=format(field.value,count);
    output.setAttribute('data-done','1');
});
button.setAttribute('data-module-ready','1');
