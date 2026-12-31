import {LoadingRing} from './loading'
import {Icon} from './icons'
import {send,type Device} from './native'
import './empty-library.css'

// Draw a small stack of video frames locally. No sample movie, image request
// or preview decoder is needed to render an empty library.
function EmptyFrames(){
  return <svg className="empty-frames" viewBox="0 0 256 128" width="256" height="128" aria-hidden="true" focusable="false">
    <defs>
      <linearGradient id="frame-rim" x2=".25" y2="1">
        <stop stopColor="#ffdfbe"/><stop offset=".36" stopColor="#bd7751"/>
        <stop offset="1" stopColor="#4a271e"/>
      </linearGradient>
      <linearGradient id="frame-glass" x2=".15" y2="1">
        <stop stopColor="#5f382b"/><stop offset=".52" stopColor="#271512"/><stop offset="1" stopColor="#100c0c"/>
      </linearGradient>
      <linearGradient id="frame-light" x2="1" y2=".35">
        <stop stopColor="#98371a"/><stop offset=".32" stopColor="#ff8226"/>
        <stop offset=".62" stopColor="#ffb855"/><stop offset="1" stopColor="#df4d15"/>
      </linearGradient>
      <linearGradient id="frame-edge" x2="0" y2="1">
        <stop stopColor="#4b413e"/><stop offset=".4" stopColor="#252124"/><stop offset="1" stopColor="#101013"/>
      </linearGradient>
      <clipPath id="frame-mask"><rect x="62" y="17" width="132" height="88" rx="15"/></clipPath>
    </defs>
    <g className="frame-wing frame-left">
      <g transform="rotate(-13 112 76)">
        <rect x="19" y="31" width="95" height="70" rx="11" fill="url(#frame-edge)" stroke="#49413f"/>
        <path d="M19 76 Q40 73 63 53L73 99H30Q19 99 19 88Z" fill="#161516"/>
      </g>
      <rect x="39" y="24" width="110" height="79" rx="13" fill="url(#frame-edge)" stroke="#795947" transform="rotate(-7 116 65)"/>
    </g>
    <g className="frame-wing frame-right">
      <g transform="rotate(13 144 76)">
        <rect x="142" y="31" width="95" height="70" rx="11" fill="url(#frame-edge)" stroke="#49413f"/>
        <path d="M237 76 Q216 73 193 53L183 99H226Q237 99 237 88Z" fill="#161516"/>
      </g>
      <rect x="107" y="24" width="110" height="79" rx="13" fill="url(#frame-edge)" stroke="#795947" transform="rotate(7 140 65)"/>
    </g>
    <g className="frame-front">
      <g clipPath="url(#frame-mask)">
        <path fill="url(#frame-glass)" d="M62 17h132v88H62z"/>
        <path d="M60 47Q85 36 133 62T197 64V105H60Z" fill="#a03a13" opacity=".46"/>
        <path d="M60 65C96 112 147 49 197 44V108H60Z" fill="url(#frame-light)"/>
        <path d="M60 66C98 117 147 51 197 45C149 59 145 105 60 98Z" fill="#ffe0a0" opacity=".32"/>
        <path d="M60 65C94 125 155 55 197 60V108H60Z" fill="#73301a"/>
        <path d="M61 74C117 128 155 68 198 58V108H61Z" fill="#341810"/>
        <path d="M61 84C114 126 157 74 198 72V108H61Z" fill="#180e0c"/>
      </g>
      <rect x="62" y="17" width="132" height="88" rx="15" stroke="url(#frame-rim)" strokeWidth="1.4" fill="none"/>
      <path d="M118 46Q118 41 123 44L146 58Q151 61 146 64L123 78Q118 81 118 76Z" fill="white"/>
    </g>
  </svg>
}

export function EmptyLibrary({device,pending,stream,search}:{device:Device;pending:boolean;stream:()=>void;search:()=>void}){
  return <section className="empty-library" aria-labelledby="empty-title">
    {pending?<div className="empty-frames finding-library"><LoadingRing/></div>:<EmptyFrames/>}
    <h1 id="empty-title" aria-live="polite">{pending?'Finding videos…':'No video'}</h1>
    <div className="empty-actions">
      {device.scan&&<button data-start className="cta light" disabled={pending} onClick={()=>send('scan')}><Icon name="find"/>Find videos</button>}
      <button data-start={!device.scan||undefined} className="cta secondary"
        onClick={()=>device.pick||device.folder?send(device.pick?'open':'folder'):search()}><Icon name="search"/>Search videos</button>
      {device.torrent&&<button className="cta secondary" onClick={stream}><Icon name="stream"/>Stream</button>}
    </div>
  </section>
}
