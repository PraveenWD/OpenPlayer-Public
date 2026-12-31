import {useEffect,useRef,useState} from 'react'
import {createPortal} from 'react-dom'
import {send,type ChatContent,type Party,type Video} from './native'
import {Icon} from './icons'
import love from '../assets/love.gif'
import laugh from '../assets/laugh.gif'
import cheer from '../assets/cheer.gif'
import './group-chat.css'

export function HostGroup({item,start,disabled=false,actionSlot}:{item:Video;start:(chat:boolean)=>void;disabled?:boolean;actionSlot?:HTMLElement|null}){
  const [group,setGroup]=useState<boolean>()
  const host=<button className="cta light" disabled={disabled||group==null} onClick={()=>group!=null&&start(group)}><Icon name="network"/>
    {item.stream?'Host this stream':item.audioOnly?'Host this audio':'Host this video'}</button>
  return <section className="room-host">
    <section className="group-options" aria-label="Create a group">
      {!item.stream&&<h3>Create a group</h3>}
      <div>{[false,true].map(chat=><button key={String(chat)} aria-pressed={group===chat} onClick={()=>setGroup(chat)}>
        {chat?'Group chat':'Watch only'}</button>)}</div>
      {item.stream?<p>Pauses while guests join. This device shares the full video over Wi-Fi.</p>:
        <p>{group===true?'Watch together with messages, emoji and GIFs over Wi-Fi.':group===false?'Play together without messages.':'Choose how to watch together on this Wi-Fi.'}</p>}
    </section>
    {actionSlot?createPortal(host,actionSlot):host}
    {!item.stream&&<p>Each guest can read all of <strong>{item.title}</strong> while you share it.</p>}
  </section>
}

const emoji=['❤️','😂','👏','🔥','😮','👍']
const stickers=[{key:'love',icon:'❤️',bytes:love},{key:'laugh',icon:'😂',bytes:laugh},{key:'cheer',icon:'⭐',bytes:cheer}]

// Blobs are created only while chat is open. Remote content never becomes a URL.
export function GroupChat({party}:{party:Party}){
  const [urls,show]=useState<Record<string,string>>({})
  const [draft,edit]=useState('')
  const [gif,choose]=useState(false)
  const [cooling,wait]=useState(false)
  const log=useRef<HTMLDivElement>(null)
  const messages=party.messages||[]
  const last=messages[messages.length-1]?.id
  useEffect(()=>{
    if(matchMedia('(prefers-reduced-motion: reduce)').matches||
        ['Off','Reduced'].includes(document.documentElement.dataset.motion||''))return
    const local:Record<string,string>={}
    for(const s of stickers)local[s.key]=URL.createObjectURL(new Blob([s.bytes],{type:'image/gif'}))
    show(local)
    return ()=>{Object.values(local).forEach(url=>URL.revokeObjectURL(url))}
  },[])
  useEffect(()=>{
    if(!cooling)return
    const timer=setTimeout(()=>wait(false),450)
    return ()=>clearTimeout(timer)
  },[cooling])
  useEffect(()=>{if(log.current)log.current.scrollTop=log.current.scrollHeight},[last])
  function post(kind:ChatContent['kind'],text:string){
    if(!text||cooling)return
    send('partyMessage',{content:{kind,text}})
    if(kind==='text')edit('')
    wait(true)
  }
  function sticker(key:string){
    const item=stickers.find(s=>s.key===key)
    return item&&urls[key]?<img src={urls[key]} width="40" height="40" alt={key+' GIF'}/>:item?.icon
  }
  return <section className="group-chat" aria-label="Group chat">
    <h4>Group chat</h4>
    <div ref={log} role="log" aria-live="polite" aria-label="Room messages" tabIndex={0}>
      {!messages.length&&<p>Only this room can see messages. Chat clears when the room closes.</p>}
      {messages.map(m=>{
        const mine=m.device===(party.role==='host'?0:party.deviceId)
        return <div key={m.id} className="chat-line" data-mine={mine}>
          <small>{mine?'You':m.device?'Device '+m.device:'Host'}</small>
          <bdi>{m.kind==='gif'?sticker(m.text):m.text}</bdi>
        </div>
      })}
    </div>
    <form onSubmit={e=>{e.preventDefault();post('text',draft.trim())}}>
      <input type="text" className="query" placeholder="Message the room" maxLength={120}
        autoComplete="off" spellCheck={false} aria-label="Message the room" value={draft}
        onChange={e=>edit(e.target.value.replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g,''))}/>
      <button className="cta light" disabled={cooling||!draft.trim()} type="submit">Send</button>
    </form>
    <div className="reactions">
      {gif?stickers.map(s=><button key={s.key} aria-label={'Send '+s.key+' GIF'} aria-disabled={cooling}
        onClick={()=>post('gif',s.key)}>{sticker(s.key)}</button>):
        emoji.map(e=><button key={e} aria-label={'Send '+e} aria-disabled={cooling} onClick={()=>post('emoji',e)}>{e}</button>)}
      <button aria-pressed={gif} onClick={()=>choose(!gif)}>{gif?'Emoji':'GIF'}</button>
    </div>
  </section>
}
