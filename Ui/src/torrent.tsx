import './stream-history.css'
import {LoadingStatus} from './loading'
import {useEffect,useLayoutEffect,useRef,useState,type ReactNode} from 'react'
import {clock,code,inProgress,progress,send,useHost,type HostState} from './native'
import {Art} from './library'
import {observePoster} from './poster-queue'
import {useArtworkId,type Video} from './native'
import {Icon} from './icons'
import {TorrentConsent} from './stream-privacy'

// Copying from a share sheet can surround a URI with quotes, angle brackets
// or a direction mark. Never split a message into links or rewrite its query.
function address(value:string){
  const raw=value.trim().replace(/^[\u200b\u200e\u200f]+|[\u200b\u200e\u200f]+$/g,'')
    .replace(/^(?:<([^<>]+)>|"([^"]+)"|'([^']+)')$/,'$1$2$3')
    .replace(/^magnet:\/\/\?/i,'magnet:?')
  if(!/^magnet:\?/i.test(raw)||/[\u0000-\u001f\\]/.test(raw))return
  try{
    const url=new URL(raw
      .replace(/&(?:amp;|#38;|#x26;)(?=(?:xt|tr|dn|ws|x\.pe)(?:\.\d{1,3})?=)/gi,'&')
      .replace(/(^magnet:\?|&)(xt|tr|ws|x\.pe)\.\d{1,3}=/gi, '$1$2='))
    if(url.username||url.password||url.href.length>16384)return
    if(![...url.searchParams].some(([k,v])=>
      k.toLowerCase()==='xt'&&/^urn:(?:btih:(?:[\da-f]{40}|[a-z2-7]{32})|btmh:1220[\da-f]{64})$/i.test(v)))return
    return url
  }catch{return}
}

function fileSize(bytes:number){
  if(bytes<1000)return bytes+' B'
  if(bytes<1e6)return (bytes/1e3).toFixed(1)+' KB'
  if(bytes<1e9)return (bytes/1e6).toFixed(1)+' MB'
  return (bytes/1e9).toFixed(2)+' GB'
}

function HistoryCover({item}:{item:Video}){
  const node=useRef<HTMLSpanElement>(null)
  const matched=!!useArtworkId(item.id)
  useEffect(()=>{
    if(node.current)return observePoster(node.current,item.id,matched,item.metadataId||undefined)
  },[item.id,matched,item.metadataId])
  return <span className="stream-cover" ref={node}><Art item={item} kind="hero" eager/>
    {inProgress(item)&&<i style={{width:progress(item)+'%'}}/>}</span>
}

// Lock to a horizontal gesture only after the first few pixels. Vertical
// swipes remain native scrolls and keyboard / remote users can use Select.
function HistoryRow({id,children,selected,swipe}:{id:number;children:ReactNode;selected:boolean;swipe:(left:boolean)=>void}){
  const gesture=useRef<{x:number;y:number;dx:number;locked:boolean}|null>(null)
  const ignoreClick=useRef(0)
  const node=useRef<HTMLElement>(null)
  const start=(x:number,y:number)=>{
    ignoreClick.current=0
    gesture.current={x,y,dx:0,locked:false}
  }
  function move(x:number,y:number){
    const g=gesture.current
    if(!g||!node.current)return
    const dx=x-g.x,dy=y-g.y
    if(!g.locked){
      if(Math.max(Math.abs(dx),Math.abs(dy))<9)return
      if(Math.abs(dx)<Math.abs(dy)*1.5){
        // A mouse drag, unlike touch scrolling, can still synthesize a click.
        gesture.current=null;ignoreClick.current=performance.now()+380
        return
      }
      g.locked=true
    }
    g.dx=dx
    node.current.dataset.sliding=dx<0?'left':'right'
    node.current.style.setProperty('--drag',Math.max(-104,Math.min(90,dx))+'px')
  }
  function finish(cancel=false){
    const g=gesture.current
    gesture.current=null
    if(!g?.locked||!node.current)return
    delete node.current.dataset.sliding
    node.current.style.removeProperty('--drag')
    ignoreClick.current=performance.now()+380
    if(!cancel&&Math.abs(g.dx)>=Math.min(92,Math.max(60,node.current.clientWidth*.22)))swipe(g.dx<0)
  }
  return <article ref={node} data-stream-id={id} data-selected={selected||undefined}
    onTouchStart={e=>{if(e.touches.length===1)start(e.touches[0].clientX,e.touches[0].clientY);else finish(true)}}
    onTouchMove={e=>{if(e.touches.length===1)move(e.touches[0].clientX,e.touches[0].clientY)}}
    onTouchEnd={()=>finish()} onTouchCancel={()=>finish(true)}
    onMouseDown={e=>{if(e.button===0)start(e.clientX,e.clientY)}}
    onMouseMove={e=>{if(e.buttons===1)move(e.clientX,e.clientY)}}
    onMouseUp={()=>finish()} onMouseLeave={()=>finish(true)}
    onClickCapture={e=>{if(e.detail&&performance.now()<ignoreClick.current){e.preventDefault();e.stopPropagation()}}}>
    <span className="stream-swipe-hint" aria-hidden="true"><Icon name="check" size={23}/><span>Remove</span></span>
    <div className="stream-row">{children}</div>
  </article>
}

function StreamHistory({open}:{open:(item:Video)=>void}){
  const {items,rows,shelves}=useHost('library')
  const [limit,expand]=useState(12)
  const [selection,select]=useState<number[]|null>(null)
  const [dismissed,hide]=useState<number[]>([])
  const pending=useRef<number[]>([])
  const timer=useRef(0)
  const history=useRef<HTMLElement>(null)
  // Follow Home's recently played shelf, retaining individual episodes and
  // older entries beyond the shelf limit.
  const recent=shelves.find(s=>s.title==='Stream')?.rows.map(i=>items[rows[i]?.current])||[]
  const saved=[...new Set([...recent,...items])].filter(v=>v?.stream&&(v.streamed||v.position>0||v.finished)&&!dismissed.includes(v.id))
  const chosen=saved.filter(v=>selection?.includes(v.id))
  const selecting=selection!=null
  // Delay only the library mutation. The swipe removes the row immediately.
  // Flush before navigation or playback while the native host can still edit.
  function flush(){
    window.clearTimeout(timer.current)
    const ids=pending.current
    pending.current=[]
    for(const id of ids)send('forget',{id})
  }
  useEffect(()=>{
    const before=(e:Event)=>{
      if(e.target instanceof Element&&e.target.closest('.stream-route-prompt'))return
      if(!history.current?.contains(e.target as Node)&&pending.current.length){flush();hide([])}
    }
    document.addEventListener('click',before,true)
    window.addEventListener('pagehide',flush)
    return ()=>{
      document.removeEventListener('click',before,true)
      window.removeEventListener('pagehide',flush)
      flush()
    }
  },[])
  function dismiss(ids:number[]){
    window.clearTimeout(timer.current)
    pending.current=[...new Set([...pending.current,...ids])]
    hide(pending.current)
    select(null)
    timer.current=window.setTimeout(()=>{flush();hide([])},5000)
  }
  function undo(){
    window.clearTimeout(timer.current)
    pending.current=[];hide([])
  }
  function toggle(id:number){
    select(list=>list?.includes(id)?list.filter(n=>n!==id):[...list||[],id])
  }
  if(!saved.length&&!dismissed.length)return null
  return <section className="stream-history" ref={history} aria-label="Stream history">
    <div className="stream-history-head">
      <h3>{selecting?chosen.length+' selected':'Stream history'}</h3>
      {selecting?<div>
        <button data-stream-cancel onClick={()=>select(null)}>Cancel</button>
        <button disabled={!chosen.length} onClick={()=>dismiss(chosen.map(v=>v.id))}>Remove</button>
      </div>:!!saved.length&&<button onClick={()=>select([])}>Select</button>}
    </div>
    <div className="stream-saved">
    {saved.slice(0,limit).map(v=>{
      const label=v.title+(v.episode!=null?' · '+code(v):'')
      const checked=!!selection?.includes(v.id)
      return <HistoryRow key={v.id} id={v.id} selected={checked}
          swipe={left=>left?dismiss([v.id]):toggle(v.id)}>
          <button className="stream-entry" onClick={()=>{
            if(selecting){toggle(v.id);return}
            open(v)
          }} aria-pressed={selecting?checked:undefined} aria-label={(selecting?'Select ':'Open ')+label}>
            <HistoryCover item={v}/>
            <b dir="auto">{v.title}</b>
            <small><span>{code(v)}{inProgress(v)?' · '+clock(v.position):''}</span>
              {!!v.streamBytes&&<span className="stream-size">{fileSize(v.streamBytes)}</span>}
            </small>
          </button>
        {selecting&&<button className="stream-check" aria-label={'Toggle '+label} aria-pressed={checked}
          onClick={()=>toggle(v.id)}>{checked&&<Icon name="check" size={18}/>}</button>}
      </HistoryRow>
    })}
    </div>
    {dismissed.length>0&&<div className="stream-undo" role="status">
      <span>{dismissed.length===1?'Stream removed':dismissed.length+' streams removed'}</span>
      <button data-stream-cancel onClick={undo}>Undo</button>
    </div>}
    {saved.length>limit&&<button className="choice" onClick={()=>expand(limit+12)}>Show more</button>}
  </section>
}

function SavedReview({title,bytes,canProxy,canDirect,changing,ready,choose,settings}:{
  title:string;bytes?:number;canProxy:boolean;canDirect:boolean;changing:boolean;ready:boolean
  choose:(direct:boolean)=>void;settings:()=>void
}){
  const safe=useRef<HTMLButtonElement>(null)
  useLayoutEffect(()=>{safe.current?.focus({preventScroll:true})},[])
  const cancel=()=>send('torrentClear')
  return <div className="dimmer confirm stream-review" onClick={cancel}>
    <section className="prompt" role="dialog" aria-modal="true" aria-labelledby="stream-title"
      aria-describedby="stream-review-note" onClick={e=>e.stopPropagation()}>
      <h2 id="stream-title" dir="auto">{title}</h2>
      <p id="stream-review-note">{bytes?fileSize(bytes)+' · ':''}{canProxy?'Your proxy can see your IP and the servers you contact.':
        !ready?'No HTTPS proxy is set up.':'This source cannot use the saved proxy.'}</p>
      {canProxy?<button className="cta light" disabled={changing} onClick={()=>choose(false)}>Use proxy</button>:
        !ready&&<button className="cta light" disabled={changing} onClick={settings}>Open Settings</button>}
      {canDirect&&<button className="choice" disabled={changing} onClick={()=>choose(true)}>Review direct access</button>}
      <button className="choice" data-stream-cancel ref={safe} onClick={cancel}>Cancel</button>
    </section>
  </div>
}

type HistoryRoute='proxy'|'direct'
type SavedTorrent=HostState['torrent']
type HistoryPicker={item:Video;stage:'choose'|'checking'|'starting';error?:string}
type HistoryRun={id:number;route:HistoryRoute;before:SavedTorrent}

function HistoryRoutePrompt({selection,ready,only,changing,choose,cancel}:{
  selection:HistoryPicker;ready:boolean;only:boolean;changing:boolean
  choose:(route:HistoryRoute)=>void;cancel:()=>void
}){
  const close=useRef<HTMLButtonElement>(null)
  useLayoutEffect(()=>{close.current?.focus({preventScroll:true})},[])
  const waiting=selection.stage!=='choose'
  return <div className="dimmer confirm stream-review stream-route-prompt" onClick={cancel}>
    <section className="prompt" role="dialog" aria-modal="true" aria-labelledby="stream-route-title"
      aria-describedby="stream-route-note" onClick={e=>e.stopPropagation()}>
      <h2 id="stream-route-title" dir="auto">{selection.item.title}</h2>
      <p id="stream-route-note">{waiting?
        (selection.stage==='checking'?'Checking the saved stream…':'Starting the stream…'):
        only?'Proxy only is on. Direct connections are blocked.':
        'Without a proxy, trackers, peers and DHT can see your public IP and torrent ID. This choice applies to this stream only.'}</p>
      {!waiting&&!ready&&<p>No HTTPS proxy is saved. With proxy opens Settings.</p>}
      {selection.error&&<p role="alert">{selection.error}</p>}
      {!waiting&&<div className="stream-route-actions">
        <button type="button" className="cta light" disabled={changing} onClick={()=>choose('proxy')}>With proxy</button>
        <button type="button" className="cta secondary" disabled={only||changing} onClick={()=>choose('direct')}>Without proxy</button>
      </div>}
      <button type="button" className="choice stream-route-cancel" data-stream-cancel ref={close} disabled={selection.stage==='starting'} onClick={cancel}>Cancel</button>
    </section>
  </div>
}

export function TorrentPicker({busy,changing,settings,covered}:{covered:boolean;changing:boolean;settings:()=>void;busy:boolean}){
  const torrent=useHost('torrent')
  const proxy=useHost('streamProxy')
  const [consent,ask]=useState<{url:string}|{id:number;token:number}>()
  const [retry,remember]=useState('')
  const [historyRoute,showHistoryRoute]=useState<HistoryPicker>()
  const historyRun=useRef<HistoryRun|null>(null)
  // Abandoned local review replies must never reopen the prompt or start playback.
  const abandoned=useRef<{id:number;state:SavedTorrent}|null>(null)
  const ready=!!proxy?.ready
  // The native host starts closed until it restores this device's preference.
  const only=!proxy||!!proxy.only
  useEffect(()=>{
    if(!only)return
    ask(undefined)
    remember('')
    if(torrent?.once)send('torrentClear')
  },[only,torrent?.once])
  const first=useRef<HTMLButtonElement>(null)
  const picker=useRef<HTMLElement>(null)
  const [raw,edit]=useState('')
  const abandonedReply=!!(torrent&&abandoned.current&&
    (torrent===abandoned.current.state||torrent.savedId===abandoned.current.id||!!torrent.error&&!torrent.savedId))
  const currentTorrent=historyRoute||abandonedReply?undefined:torrent
  const review=currentTorrent?.savedId&&currentTorrent.token&&currentTorrent.files?.length===1&&!currentTorrent.pending?currentTorrent.files[0]:undefined
  const files=review?undefined:currentTorrent?.files
  const pending=currentTorrent?.pending
  const previous=useRef<number|undefined>(undefined)
  const link=address(raw)
  const needsDiscovery=!!link&&![...link.searchParams].some(([k,v])=>
    k.toLowerCase()==='x.pe'||(k.toLowerCase()==='tr'&&/^https?:/i.test(v)))
  // The picker reuses its scrollport across file selection, permission and
  // error states. Never leave a new screen scrolled down into old history.
  useLayoutEffect(()=>{
    const box=picker.current?.closest('.feed')
    if(torrent?.savedId&&!torrent.error){
      previous.current=torrent.savedId
      return
    }
    if(previous.current){
      const card=box?.querySelector<HTMLButtonElement>('[data-stream-id="'+previous.current+'"] .stream-entry')
      previous.current=undefined
      if(card){card.focus({preventScroll:true});return}
    }
    if(box)box.scrollTop=0
    if(document.body.dataset.remote==='true'&&!pending&&!consent){
      first.current?.focus({preventScroll:true})
    }
  },[pending,torrent?.token,torrent?.error,torrent?.savedId,!!consent])
  function restoreHistory(id:number){
    requestAnimationFrame(()=>{
      const button=picker.current?.querySelector<HTMLButtonElement>('[data-stream-id="'+id+'"] .stream-entry')
      if(button&&!button.closest('[inert]'))button.focus({preventScroll:true})
    })
  }
  function leaveHistory(){
    if(!historyRoute||historyRoute.stage==='starting')return
    if(historyRun.current){
      abandoned.current={id:historyRoute.item.id,state:torrent}
      historyRun.current=null
    }
    showHistoryRoute(undefined)
    restoreHistory(historyRoute.item.id)
  }
  function chooseHistory(route:HistoryRoute){
    if(!historyRoute||historyRun.current||busy||covered||changing)return
    if(route==='direct'&&only)return
    if(route==='proxy'&&!ready){leaveHistory();settings();return}
    const id=historyRoute.item.id
    abandoned.current=null
    historyRun.current={id,route,before:torrent}
    showHistoryRoute({...historyRoute,stage:'checking',error:undefined})
    // Existing hosts only read the saved entry locally here; network/playback
    // remains a separate command using this review's one-file token.
    send('reviewStream',{id})
  }
  useEffect(()=>{
    const run=historyRun.current
    if(!historyRoute||!run)return
    function fail(error:string){
      abandoned.current={id:run!.id,state:torrent}
      historyRun.current=null
      showHistoryRoute(prior=>prior?{...prior,stage:'choose',error}:undefined)
    }
    // No commands may be sent if native policy or session availability changed.
    if(busy||covered){fail('Stream availability changed. Choose a route again.');return}
    if(torrent===run.before||torrent?.pending||torrent?.starting)return
    if(torrent?.error){fail(torrent.error);return}
    if(historyRoute.stage==='starting'){
      historyRun.current=null
      abandoned.current=null
      showHistoryRoute(undefined)
      return
    }
    if(torrent?.savedId!==run.id||!torrent.token||!Number.isSafeInteger(torrent.token)||torrent.token<0||
      torrent.token===run.before?.token||torrent.files?.length!==1||
      !Number.isSafeInteger(torrent.files[0].id)||torrent.files[0].id<0){
      fail('Could not open this saved stream. Try again.')
      return
    }
    const file=torrent.files[0]
    if(run.route==='proxy'&&(!ready||torrent.proxyCompatible===false||torrent.once)){
      fail(ready?'This stream cannot use the saved proxy.':'No HTTPS proxy is saved.');return
    }
    if(run.route==='direct'&&(only||!torrent.peerOption||torrent.once)){
      fail(only?'Proxy only is on. Direct connections are blocked.':'Direct access is not available for this stream.');return
    }
    if(changing){fail('Proxy settings changed. Choose a route again.');return}
    run.before=torrent
    showHistoryRoute({...historyRoute,stage:'starting'})
    send(run.route==='direct'?'torrentPlayOnce':'torrentPlay',{token:torrent.token,id:file.id})
  },[torrent,historyRoute,ready,only,changing,busy,covered])
  if(busy)return <p>Leave the connected session before streaming.</p>
  const needsPeer=!!torrent?.peerOption&&!torrent.once&&(!ready||torrent.proxyCompatible===false)
  const needsProxy=!ready&&!torrent?.once&&!torrent?.peerOption
  function open(){
    if(!link||pending||changing)return
    if(only&&needsDiscovery)return
    if(only&&!ready){settings();return}
    if(!ready||needsDiscovery){ask({url:link.href});return}
    remember(!only?link.href:'')
    edit('')
    abandoned.current=null
    send('streamLink',{url:link.href})
  }
  function choose(id:number,peer=false){
    if(!torrent?.token||changing)return
    if(only&&(!ready||needsPeer||peer||torrent.once)){
      if(!ready)settings()
      return
    }
    if(needsPeer||peer){ask({token:torrent.token,id});return}
    if(needsProxy){settings();return}
    send(torrent.once?'torrentPlayOnce':'torrentPlay',{token:torrent.token,id})
  }
  function allow(){
    if(!consent||only||changing)return
    ask(undefined)
    if('url'in consent){
      edit('');remember('')
      abandoned.current=null
      send('magnetOnce',{url:consent.url})
    }else if(consent.token===torrent?.token&&torrent?.peerOption){
      send('torrentPlayOnce',{token:consent.token,id:consent.id})
    }
  }
  if(consent&&!only)return <section className="torrent-picker"><TorrentConsent changing={changing} allow={allow} cancel={()=>ask(undefined)}/></section>
  return <section className="torrent-picker" ref={picker}>
    {historyRoute&&!covered&&<HistoryRoutePrompt selection={historyRoute} ready={ready} only={only}
      changing={changing} choose={chooseHistory} cancel={leaveHistory}/>}
    {review&&!covered&&<SavedReview key={torrent?.token} title={review.title} bytes={review.bytes}
      canProxy={ready&&torrent?.proxyCompatible!==false&&!torrent?.once} ready={ready}
      canDirect={!only&&!!torrent?.peerOption&&!torrent.once} changing={changing}
      choose={direct=>choose(review.id,direct)} settings={settings}/>}
    <div inert={!!review||!!historyRoute} aria-hidden={review||historyRoute?true:undefined}>
    <div className="stream-source">
    {currentTorrent?.error&&<p role="alert">{currentTorrent.error}</p>}
    {!only&&!changing&&currentTorrent?.error&&retry&&!raw&&<button className="choice" onClick={()=>ask({url:retry})}>Try magnet without proxy</button>}
    {pending?<><LoadingStatus>{currentTorrent?.link?'Opening link…':'Opening torrent…'}</LoadingStatus>
      {currentTorrent?.link&&<button className="choice" data-stream-cancel onClick={()=>send('torrentClear')}>Cancel</button>}</>:<>
      {files?.length?<>{only&&needsPeer?<p>{ready?'No proxy-compatible tracker or web seed. Choose another source.':'Set up an HTTPS proxy to play.'}</p>:torrent?.once?<p>Direct torrent access for this session only.</p>:
        needsPeer?<p>{ready?'Peer discovery needs direct access.':'No proxy is set up.'} Choose a video to review direct access.</p>:null}
        {files.map((file,index)=><div key={file.id} className="stream-option"><button ref={index===0?first:undefined}
          className="choice stream-file" data-primary={index===0||undefined} aria-label={'Play '+file.title}
          disabled={changing||only&&(!!torrent?.once||ready&&needsPeer)} onClick={()=>choose(file.id)}>
        <Icon name="play" size={20}/><span dir="auto">{file.title}</span>
        <small>{file.bytes?fileSize(file.bytes):null}</small>
      </button>
      {!only&&!changing&&torrent?.peerOption&&!torrent.once&&!needsPeer&&<button className="stream-alternate" aria-label={'Review direct access for '+file.title}
        onClick={()=>choose(file.id,true)}>Torrent won’t connect?</button>}
      </div>)}
      <button className="choice" data-stream-cancel onClick={()=>{remember('');send('torrentClear')}}>Choose another source</button></>:<>
        <label className="stream-label" htmlFor="stream-link">Magnet link</label>
        <div className="stream-actions">
          <input id="stream-link" className="query" dir="ltr" type="url" inputMode="url" autoComplete="off"
            aria-invalid={!!raw.trim()&&!link}
            autoCorrect="off" autoCapitalize="none" spellCheck={false} enterKeyHint="go" placeholder="Magnet"
            value={raw} onChange={e=>{remember('');edit(e.currentTarget.value)}} onKeyDown={e=>{
              if(e.key==='Enter'&&!e.nativeEvent.isComposing){e.preventDefault();e.stopPropagation();if(!e.repeat)open()}
            }}/>
          <button className="cta light" disabled={!link||changing||only&&needsDiscovery} onClick={open}><Icon name="stream" size={20}/>Open link</button>
          <button className="cta secondary" ref={first} data-primary onClick={()=>{abandoned.current=null;edit('');send('torrentPick')}}>
            <Icon name="folder" size={21}/>Torrent file
          </button>
        </div>
        {raw.trim()&&!link&&<p role="alert">Paste a valid magnet link.</p>}
        {needsDiscovery&&<p>{only?'This magnet needs a proxy-compatible tracker or peer.':'Peer discovery requires your permission.'}</p>}
        {only&&!ready&&<p>Set up an HTTPS proxy in Settings to stream. <button className="stream-settings" onClick={settings}>Open Settings</button></p>}
      </>}
    </>}
    </div>
    {(!pending||!!torrent?.savedId)&&!files?.length&&!raw.trim()&&
      <StreamHistory open={item=>showHistoryRoute({item,stage:'choose'})}/>}
    </div>
  </section>
}
