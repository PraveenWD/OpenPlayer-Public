
import {useEffect,useState} from 'react'

export type ShortcutAction='playPause'|'back10'|'forward10'|'fullscreen'|'mute'
export const shortcutDefaults:Record<ShortcutAction,string>={
  playPause:' ',
  back10:'ArrowLeft',
  forward10:'ArrowRight',
  fullscreen:'f',
  mute:'m',
}
const storageKey='open-player.shortcuts.v1'
export const keyChoices:Record<ShortcutAction,string[]>={
  playPause:[' ','Enter','p'],back10:['ArrowLeft','j','a'],forward10:['ArrowRight','l','d'],
  fullscreen:['f','F11'],mute:['m','u'],
}
export function readShortcuts():Record<ShortcutAction,string>{
  const next={...shortcutDefaults}
  try{
    const saved=JSON.parse(localStorage.getItem(storageKey)||'{}') as Record<string,unknown>
    for(const action of Object.keys(next) as ShortcutAction[]){
      const key=saved[action]
      if(typeof key==='string'&&keyChoices[action].includes(key))next[action]=key
    }
  }catch{}
  return next
}
export function writeShortcut(action:ShortcutAction,key:string){
  if(!keyChoices[action].includes(key))return readShortcuts()
  const next=readShortcuts()
  next[action]=key
  try{localStorage.setItem(storageKey,JSON.stringify(next));window.dispatchEvent(new CustomEvent('open-player-shortcuts'))}catch{}
  return next
}
export function resetShortcuts(){
  try{localStorage.removeItem(storageKey);window.dispatchEvent(new CustomEvent('open-player-shortcuts'))}catch{}
  return {...shortcutDefaults}
}
export function useShortcutsState(){
  const [state,setState]=useState(readShortcuts)
  useEffect(()=>{
    const refresh=()=>setState(readShortcuts())
    window.addEventListener('open-player-shortcuts',refresh)
    window.addEventListener('storage',refresh)
    return ()=>{window.removeEventListener('open-player-shortcuts',refresh);window.removeEventListener('storage',refresh)}
  },[])
  return state
}
export const displayKey=(key:string)=>key===' '?'Space':key.length===1?key.toUpperCase():key.replace('Arrow','')
