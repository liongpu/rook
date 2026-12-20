import config from 'config' with {type:'json'};
import {format} from 'format';
document.getElementById('status').textContent=format('Rook',config.prefix);
globalThis.fixtureOut={text:document.getElementById('status').textContent,marker:config.marker};
