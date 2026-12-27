import {count,increment} from './warm-module-store.js';
import {format} from './warm-module-format.js';
increment();
const output=document.getElementById('status');
output.textContent=format('Rook',count);
globalThis.fixtureOut={text:output.textContent,count,sharedRuns:globalThis.moduleSharedRuns,currentScript:document.currentScript===null};
