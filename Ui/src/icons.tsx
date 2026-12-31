import {LoadingRing} from './loading'
import {type ReactNode} from 'react'
const icons:Record<string,ReactNode>={
  play:<path fill="currentColor" stroke="none" d="M5 3.8Q5 1.6 7 2.7L21 11q1.8 1 0 2L7 21.3Q5 22.4 5 20.2Z"/>,
  pause:<g fill="currentColor" stroke="none"><rect x="5" y="3" width="5" height="18" rx="1.5"/><rect x="14" y="3" width="5" height="18" rx="1.5"/></g>,
  stream:<><path d="M6.5 5a9 9 0 0 0 0 14M17.5 5a9 9 0 0 1 0 14"/><path fill="currentColor" stroke="none" d="M9 7.5a.6.6 0 0 1 1-.5l7 4.5a.6.6 0 0 1 0 1L10 17a.6.6 0 0 1-1-.5Z"/></>,
  search:<><circle cx="10.2" cy="10.2" r="7.5"/><path d="m15.8 15.8 5.35 5.35" strokeWidth="2.5"/></>,
  home:<path d="m2 10.6 8.8-7.7q1.2-1.05 2.4 0l8.8 7.7M4.5 8.9v10.55c0 1.15.7 1.8 1.85 1.8h3.25v-6.2a1 1 0 0 1 1-1h2.8a1 1 0 0 1 1 1v6.2h3.25c1.15 0 1.85-.65 1.85-1.8V8.9"/>,
  list:<path d="M5 3h14v19l-7-5-7 5Z"/>,
  library:<><path d="M3 4v16m4-16v16m4-16v16m4-15 5 15"/></>,
  add:<path d="M12 3v18M3 12h18"/>,
  check:<path d="m3 13 6 6L21 5"/>,
  videoCamera:<><rect x="2.5" y="5.5" width="13.5" height="13" rx="2.5"/><path d="m16 10 5.5-3v10L16 14"/></>,
  settings:<><path d="M9 3.5 10 1.8h4L15 4l2 1 2.4-.1 2 3.5-1.4 2v3.2l1.4 2-2 3.5L17 19l-2 1-1 2.2h-4L9 20l-2-1-2.4.1-2-3.5 1.4-2v-3.2l-1.4-2 2-3.5L7 5Z"/><circle cx="12" cy="12" r="3.5"/></>,
  close:<path d="m5 5 14 14M19 5 5 19"/>,
  back:<path d="m15.5 4-8 8 8 8"/>,
  right:<path d="m8 4 8 8-8 8"/>,
  down:<path d="m4 8 8 8 8-8"/>,
  more:<g fill="currentColor" stroke="none">{[5,12,19].map(x=><circle key={x} cx={x} cy="12" r="2"/>)}</g>,
  info:<><circle cx="12" cy="12" r="9.5"/><path d="M12 11v6M12 7v.7"/></>,
  recent:<><path d="M4 8a9 9 0 1 1-.5 7M2 4v5h5M12 7v6l3 2"/></>,
  shuffle:<path d="M3 6h2c5 0 8 12 13 12h3m-3-3 3 3-3 3M3 18h2c2 0 3-1 5-3.5M14 9c1.5-2 2.6-3 4-3h3m-3-3 3 3-3 3"/>,
  repeat:<path d="M3 11V9c0-2 1-3 3-3h14m-3-3 3 3-3 3m4 4v2c0 2-1 3-3 3H4m3 3-3-3 3-3"/>,
  menu:<path d="M3 6h18M3 12h18M3 18h18"/>,
  find:<><path d="M3 9V6a3 3 0 0 1 3-3h3m6 0h3a3 3 0 0 1 3 3v3m0 6v3a3 3 0 0 1-3 3h-3m-6 0H6a3 3 0 0 1-3-3v-3"/><path d="M9.5 7.8v8.4L16.5 12Z" fill="currentColor" stroke="none"/></>,
  folder:<path d="M2 6q0-2 2-2h6l2 3h8q2 0 2 2v9q0 2-2 2H4q-2 0-2-2Z"/>,
  episodes:<><rect x="2" y="8.5" width="20" height="13" rx="3"/><path d="M4.65 5.1h14.7M7.8 2h8.4"/><path fill="currentColor" stroke="none" d="M9.8 12.45q0-.95.86-.5l4.7 2.65q.8.42 0 .9l-4.7 2.65q-.86.45-.86-.5Z"/></>,
  volume:<><path fill="currentColor" stroke="none" d="M1 10a1.6 1.6 0 0 1 1.6-1.6h3.1l4.2-3.9c.9-.8 2.1-.4 2.1.9v13.2c0 1.3-1.2 1.7-2.1.9l-4.2-3.9H2.6A1.6 1.6 0 0 1 1 14Z"/><path d="M15.35 8.35a5.4 5.4 0 0 1 0 7.3m3-10.25a9.65 9.65 0 0 1 0 13.2"/></>,
  muted:<><path fill="currentColor" stroke="none" d="M1.5 9H6l5.6-5.6v17.2L6 15H1.5Z"/><path d="m15 9 6 6m0-6-6 6"/></>,
  audio:<path d="M3 10v4m3-7v10m3-9v8m3-13v18m3-15v12m3-10v8m3-6v4"/>,
  subtitles:<path d="M6.25 17.7h-.5A3.75 3.75 0 0 1 2 13.95v-6.2A3.75 3.75 0 0 1 5.75 4h12.5A3.75 3.75 0 0 1 22 7.75v6.2a3.75 3.75 0 0 1-3.75 3.75H13l-4.2 3.1q-.8.55-.8-.5v-2.6ZM6.1 9h11.8M6.1 12.7h3.8m3.3 0h4.7"/>,
  speed:<><circle cx="12" cy="12" r="9.8"/><path d="M12 5v1m-5 1 1 1m-3 4h1m12 0h1m-3 5-1-1M7 17l1-1m4-4 5-5"/><circle cx="12" cy="12" r="1.2"/></>,
  cast:<><path d="M2 8V5a1.5 1.5 0 0 1 1.5-1.5h17A1.5 1.5 0 0 1 22 5v14a1.5 1.5 0 0 1-1.5 1.5H15M2 11a10 10 0 0 1 10 10M2 15a6 6 0 0 1 6 6"/><circle cx="3.2" cy="19.8" r="1.65" fill="currentColor" stroke="none"/></>,
  pip:<><rect x="1.75" y="4" width="20.5" height="16" rx="3.5"/><path d="m5.4 7.7 3.3 3.2M6 11h3V8" strokeWidth="1.55"/><rect fill="currentColor" stroke="none" x="11" y="10.3" width="8.8" height="7.1" rx="1.7"/></>,
  findServer:<g strokeWidth="1.45"><path d="M3.4 5C.2 8.9.2 15.1 3.4 19m2.3-11.8c-2 2.7-2 6.9 0 9.6m2-7.2a4.8 4.8 0 0 0 0 4.8M20.6 5c3.2 3.9 3.2 10.1 0 14m-2.3-11.8c2 2.7 2 6.9 0 9.6m-2-7.2a4.8 4.8 0 0 1 0 4.8"/><rect x="9" y="6.5" width="6" height="4.4" rx="1"/><rect x="9" y="13.1" width="6" height="4.4" rx="1"/><path d="M10.9 8.7h.1m-.1 6.6h.1"/></g>,
  localServer:<><rect x="3" y="3" width="18" height="7" rx="2"/><rect x="3" y="14" width="18" height="7" rx="2"/><path d="M7 6.5h.15M7 17.5h.15"/></>,
  forwardShare:<path d="M3 20c1-8 5-11 11-11V4l8 8-8 7v-5c-4 0-8 2-11 6Z"/>,
  people:<><circle cx="9" cy="8" r="3.5"/><path d="M2 20v-2a7 5 0 0 1 14 0v2H2Zm13-16a4 4 0 0 1 0 8m3 2q4 1 4 6h-3"/></>,
  note:<path d="M9 17V6l11-3v12m-11 2a3 2.5 0 1 1-6 0 3 2.5 0 1 1 6 0Zm11-2a3 2.5 0 1 1-6 0 3 2.5 0 1 1 6 0ZM9 9l11-3"/>,
  share:<><path d="m8.7 10.6 6.6-3.8m-6.6 6.6 6.6 3.8"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="5.3" r="3"/><circle cx="18" cy="18.7" r="3"/></>,
  'thumb-up':<path d="M7 10v10H4a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2h3Zm0 10h9.7a2 2 0 0 0 1.9-1.4l2.1-6A2 2 0 0 0 18.8 10H14l1.1-4.1A3 3 0 0 0 12.2 2L7 10v10Z"/>,
  'thumb-down':<path d="M7 14V4H4a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h3Zm0-10h9.7a2 2 0 0 1 1.9 1.4l2.1 6A2 2 0 0 1 18.8 14H14l1.1 4.1a3 3 0 0 1-2.9 3.9L7 14V4Z"/>,
  fullscreen:<path d="M9 3H3v6m12-6h6v6M3 15v6h6m12-6v6h-6"/>,
  fit:<><rect x="2" y="5" width="20" height="14" rx="2"/><path d="m9 15 6-6m-4 0h4v4"/></>,
  lock:<><rect x="4.6" y="10" width="14.8" height="11.4" rx="3.2"/><path d="M7.65 10V6.75a4.35 4.35 0 0 1 8.7 0V10m-4.35 4.2v2.9"/></>,
  next:<><path fill="currentColor" stroke="none" d="M4 4v16l13-8Z"/><path d="M19 4v16"/></>,
  sun:<><circle cx="12" cy="12" r="4.2"/><path d="M12 1v3m0 16v3M1 12h3m16 0h3M4.3 4.3l2.1 2.1m11.2 11.2 2.1 2.1M4.3 19.7l2.1-2.1M17.6 6.4l2.1-2.1"/></>,
  pin:<><path d="M12 20c4-5 7-8 7-12a7 7 0 0 0-14 0c0 4 3 7 7 12ZM4 22h16"/><circle cx="12" cy="8" r="2.3"/></>,
  network:<><rect x="2" y="3" width="20" height="13" rx="2"/><path d="m7 21 5-6 5 6Z"/></>
}
export function AppMark() {
  return <img className="open-mark" alt="Open Player" src="./open-player.png" draggable={false}/>
}

// One transparent asset for the app header, launchers and missing artwork.
export function OpenMark({className='open-mark-fallback'}:{className?:string}) {
  return <img className={'open-mark '+className} src="./open-player.png" alt="" draggable={false}/>
}

// The card itself is the orange field. Centre the entire mark, including
// the triangle, so it stays balanced when the card expands.
export function CoverMark(){
  return <svg className="open-mark cover-mark" viewBox="0 0 308 268" aria-hidden="true" fill="#000">
    <path d="M257 81 A134 134 0 1 0 257 187 L198 220 Q176 233 160 201 A72 72 0 1 1 160 67 Q176 35 198 48 Z"/>
    <path d="M172 76 Q172 52 194 64 L296 120 Q319 134 296 148 L194 204 Q172 216 172 192 Z"/>
  </svg>
}

export function Icon({name,size=23}:{name:string;size?:number}) {
  return <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.85" strokeLinecap="round" strokeLinejoin="round">{icons[name]}</svg>
}
export function Skip({seconds,forward=false}:{seconds:number;forward?:boolean}) {
  return <svg width="36" height="36" viewBox="0 0 36 36" aria-hidden="true">
    <path transform={forward?'translate(36 0) scale(-1 1)':undefined} d="M16 5a13.1 13.1 0 1 1-7.4 4M20 1l-5 4 5 4" stroke="currentColor" strokeWidth="2.6" fill="none" strokeLinecap="round" strokeLinejoin="round"/>
    <text x="18" y="23" fontSize="12" textAnchor="middle" fill="currentColor" fontWeight="700">{seconds}</text>
  </svg>
}
export function Tool({name,label,click,style='',size=23,pending=false,unavailable}:{name:string;label:string;click:()=>void;style?:string;size?:number;pending?:boolean;unavailable?:string}) {
  return <button aria-label={label} title={unavailable||label} className={'tool '+style} aria-busy={pending||undefined} aria-disabled={unavailable?true:undefined}
    aria-description={unavailable} onClick={unavailable?undefined:click}>{pending?<LoadingRing/>:<Icon name={name} size={size}/>}</button>
}
