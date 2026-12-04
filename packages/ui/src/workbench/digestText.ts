// SPDX-License-Identifier: Apache-2.0
/** Compact inline SHA-256 labels retain their exact value for inspection. */
export function digestText<N>(h:(tag:string,props:Record<string,unknown>,text:string)=>N,text:string):(N|string)[] {
  return text.split(/(\b[0-9a-f]{64}\b)/gi).map((part,i)=>i%2===0 ? part :
    h('code',{title:part,tabIndex:0},part.slice(0,12)+'…'));
}
