import {LoadingRing} from './loading'
import {useState,useEffect,useLayoutEffect,useMemo,useRef,memo} from 'react'
import {bindPoster,knownTitle,readyPoster} from './posters'
import {observePoster} from './poster-queue'
import {closePoster,resetPosterRow,showPoster} from './poster-hover'
import {OpenMark,CoverMark,Icon,Tool} from './icons'
import {SeriesArt} from './series'
import {useTitlePreview} from './previews'
import {StreamPoster} from './stream-art'
import {motionScale,reduceMotion,smoothMotion,usePullToClose,useSelectionLine} from './motion'
import {TitleInfo,MoreDetails,LanguageBar,moreAvailable,starring,useStreams} from './title'
import {clock,code,reactionKey,duration,inProgress,play,preference,deferArtwork,progress,send,summary,useArtworkId,useFacts,useHost,useSurface,type Video,type Row,type Details,type StreamKind} from './native'
import {autoFocusElement,useWheelScroll} from './navigation'

export type Tab = 'Home'|'Shows'|'Movies'|'Audio'|'Stream'|`Genre:${string}`|'Search'|'Recently Added'
export const browseTabs:Tab[]=['Home','Shows','Movies']
export const buttonText=(v:Video)=>inProgress(v)?'Resume':v.finished?'Play again':'Play'

type TitleReaction='like'|'dislike'|null
function readTitleReaction(id:number):TitleReaction {
  try {
    const value=localStorage.getItem(reactionKey(id))
    return value==='like'||value==='dislike'?value:null
  } catch { return null }
}
function useTitleReaction(id:number){
  const [reaction,setReaction]=useState<TitleReaction>(()=>readTitleReaction(id))
  useEffect(()=>setReaction(readTitleReaction(id)),[id])
  const choose=(next:Exclude<TitleReaction,null>)=>{
    const value=reaction===next?null:next
    setReaction(value)
    try {
      if(value)localStorage.setItem(reactionKey(id),value)
      else localStorage.removeItem(reactionKey(id))
    } catch { /* Storage can be unavailable in a private WebView. */ }
  }
  return {reaction,choose}
}
function TitleReactions({id,title}:{id:number;title:string}){
  const {reaction,choose}=useTitleReaction(id)
  const button=(kind:Exclude<TitleReaction,null>,label:string)=><button
    className={'reaction-button reaction-'+kind}
    aria-label={reaction===kind?'Remove '+label.toLowerCase():label}
    aria-pressed={reaction===kind}
    onClick={()=>choose(kind)}>
    <Icon name={kind==='like'?'thumb-up':'thumb-down'} size={21}/><span>{label}</span>
  </button>
  return <div className="title-reactions" role="group" aria-label={'Rate '+title}>
    {button('like','Like')}{button('dislike','Unlike')}
  </div>
}

function Still({path,priority,style='',loaded,availability}:{path:string;priority:'high'|'auto'|'low';style?:string;loaded?:(file:string)=>void;availability?:(present:boolean)=>void}){
  const picture=useRef<HTMLImageElement>(null)
  function failed(img:HTMLImageElement){
    img.hidden=true
    availability?.(false)
    if(deferArtwork()&&path.startsWith('./art/'))img.dataset.deferred='true'
  }
  // A sort or a progress update can change priority, never the picture.
  // Leave the existing decode and measured card in place in that case.
  useLayoutEffect(()=>{
    const img=picture.current!
    return bindPoster(img,path,priority,()=>failed(img))
  },[path])
  return <img draggable={false} ref={picture} className={loaded?style:'art '+style} data-file={path}
    fetchPriority={priority} decoding="async" alt="" onError={e=>failed(e.currentTarget)} onLoad={e=>{
      const img=e.currentTarget
      delete img.dataset.deferred
      img.hidden=false
      img.classList.add('loaded')
      availability?.(true)
      loaded?.(path)
    }}/>
}

function WideArtwork({id,stream}:{id:number;stream?:boolean}){
  // Most titles have a wide image. Ask for the vertical cover only when
  // the backdrop is unavailable. Stream heroes already need a confirmed
  // cover to appear, so keep that same image behind the pending backdrop.
  const [missing,setMissing]=useState(false)
  return <>
    {(stream||missing)&&<Still key="cover" path={'./matched/'+id+'/poster'} priority="high" style="matched-art"/>}
    <Still key="wide" path={'./matched/'+id+'/backdrop'} priority="high" style="matched-art" availability={ok=>setMissing(!ok)}/>
  </>
}

function MatchedArt({id,role,featured,stream}:{id:number;role:'poster'|'backdrop';featured?:Details|null;stream?:boolean}){
  const known=useArtworkId(id)
  const match=known||featured?.id
  if(!match||preference('online')!=='On')return null
  if(role==='backdrop')return <WideArtwork key={id+':'+match} id={id} stream={stream}/>
  return <Still key={match+role} path={'./matched/'+id+'/poster'} priority="low" style="matched-art"/>
}

function TitleName({item,data,textOnly=false}:{item:Video;data?:Details|null;textOnly?:boolean}){
  const windows=useHost('device')?.platform==='windows'&&!item.audioOnly&&!item.stream
  const known=useArtworkId(item.id)
  const source=textOnly?'':(known||data?.id)&&preference('online')==='On'?'./matched/':windows?'./art/':''
  const path=source?source+item.id+'/logo':''
  const logoKey=path+(known||data?.id||'')
  const [logo,setLogo]=useState('')
  const loaded=path&&(logo===logoKey||readyPoster(path))
  return <h1 aria-label={item.title} title={textOnly?item.title:undefined} className={(item.episode==null?'movie-name ':'')+(item.title.length>20?'long ':'')+(loaded?'has-logo':'')}>
    <span>{item.title}</span>
    {path&&<Still key={logoKey} path={path} priority="high" style="title-logo" loaded={()=>setLogo(logoKey)}/>}
  </h1>
}

// The native player can rotate a phone while the library is hidden. Keep
// its existing artwork until the original browsing orientation is restored.
function usePortraitArtwork(){
  const video=useSurface()
  const portrait=matchMedia('(orientation:portrait)').matches
  const [shown,show]=useState(portrait)
  const playing=!!video&&!video.sample
  const restoring=useRef(false)
  useLayoutEffect(()=>{
    if(playing){
      restoring.current=true
      return
    }
    // Back can arrive before Android restores the original viewport. Keep
    // the decoded picture in place through that transition. A real rotation
    // still gets its matching picture once the viewport has settled.
    if(shown===portrait){
      restoring.current=false
      return
    }
    const task=window.setTimeout(()=>{
      if(matchMedia('(orientation:portrait)').matches===portrait)show(portrait)
    },restoring.current?1500:240)
    return ()=>window.clearTimeout(task)
  },[portrait,shown,playing])
  return shown
}

function StreamMark({item}:{item?:Video}){
  return item?.stream?<span className="stream-mark"><Icon name="stream" size={13}/>Stream</span>:null
}

// A saved stream has exactly one local, protected card. Browsing its
// artwork must never resolve the source or start a video preview.
function StreamCover({id,eager,others}:{id:number;eager?:boolean;others?:number[]}){
  return <>
    <StreamPoster id={id} others={others}/>
    <Still key={id} path={'./art/'+id+'/card'} style="saved-stream" priority={eager?'auto':'low'}/>
  </>
}

// Keep the placeholder out of the image cache. A decoded sibling hides it
// immediately, even on older TV WebViews that have no :has() support.
function PosterFallback({card=false}:{card?:boolean}){
  return <span className={'poster-fallback'+(card?' missing-cover':'')} aria-hidden="true">{card?<CoverMark/>:<OpenMark/>}</span>
}

export const Art=memo(function Art({item,kind='card',eager=false,portrait=false,featured}:{item?:Video;kind?:'hero'|'card';eager?:boolean;portrait?:boolean;featured?:Details|null}) {
  if(item?.audioOnly)return <span className={'audio-cover '+kind} aria-hidden="true"><Icon name="audio" size={68}/></span>
  if(!item)return <span className="empty-hero-art" aria-hidden="true"/>
  const localKind=kind==='hero'&&portrait?'portrait':kind
  const path='./art/'+item.id+'/'+localKind
  return <>
    {item?.stream?<StreamCover id={item.id} eager={eager||kind==='hero'}/>:<Still key={path} path={path} priority={kind==='hero'?'high':eager?'auto':'low'}/>}
    <MatchedArt id={item.id} featured={featured} stream={item.stream} role={kind==='hero'&&!portrait?'backdrop':'poster'}/>
    <PosterFallback card={kind==='card'}/>
  </>
})
export function Timeline({item,completed=false,reserve=false}:{item:Video;completed?:boolean;reserve?:boolean}) {
  const done=completed&&item.finished
  if(!done&&!inProgress(item))return reserve?<span className="film-progress-space" aria-hidden="true"/>:null
  return <div className="progress" aria-label={done?'Watched':clock(item.position)+' of '+clock(item.duration)}><i style={{width:done?'100%':progress(item)+'%'}}/></div>
}
// A change to the resume episode must not replace the series poster.
function SeriesCard({row,eager}:{row:Row;eager?:boolean}){
  const library=useHost('library')
  const first=library.items[row.entries[0]]
  const item=library.items[row.current]
  const currentMatch=useArtworkId(item.id)
  const [last,setLast]=useState(()=>row.entries.map(i=>library.items[i].id).find(id=>knownTitle(id))||item.id)
  const previousMatch=useArtworkId(last)
  const picture=row.entries.find(i=>library.scenes?.[library.items[i].id]!=null)
  useLayoutEffect(()=>{
    if(currentMatch&&!previousMatch)setLast(item.id)
  },[currentMatch,item.id,previousMatch])
  const local=picture===undefined?first:library.items[picture]
  return <>{local.stream?<StreamCover id={item.id} eager={eager} others={row.entries.map(i=>library.items[i].id)}/>:<Still path={'./art/'+local.id+'/card'} priority={eager?'auto':'low'}/>}
    <MatchedArt id={previousMatch?last:item.id} role="poster"/><PosterFallback card/></>
}
type CardProps={railName?:string;row:Row;eager?:boolean;open:(row:Row,railName?:string)=>void;watching?:boolean;timeline?:boolean;focus?:(v:Video)=>void;recommend?:boolean}
export const Poster=memo(function Poster({row,railName,open,watching=false,timeline=watching,eager,focus,recommend}:CardProps) {
  useHost('settings')
  const library=useHost('library')
  const item=library.items[row.current]
  const action=watching&&inProgress(item)?'Resume':'Watch'
  const card=useRef<HTMLElement>(null)
  const online=preference('online')==='On'
  const matched=!!useArtworkId(item.id)
  useEffect(()=>{
    if(!recommend&&online&&!item.audioOnly&&card.current)return observePoster(card.current,item.id,matched,item.metadataId||undefined)
  },[online,item.audioOnly,item.id,matched,item.metadataId,recommend])
  useLayoutEffect(()=>{
    const element=card.current!
    return ()=>closePoster(element)
  },[])
  return <div className="poster-slot"><article ref={card} className={'poster'+(watching?' watching':'')} data-poster={item.id} data-expanded={recommend?'':undefined}
    onMouseEnter={event=>{if(!recommend)showPoster(event.currentTarget);focus?.(item)}}
    onMouseLeave={event=>{
      const next=event.relatedTarget
      closePoster(event.currentTarget,next instanceof Element&&!!next.closest('.poster-strip,.grid'))
    }}
    onFocus={event=>{
      if(!recommend&&document.body.dataset.remote==='true')showPoster(event.currentTarget)
      focus?.(item)
    }}
    onBlur={event=>{
      if(!event.currentTarget.contains(event.relatedTarget)&&!event.currentTarget.matches(':hover'))closePoster(event.currentTarget,event.relatedTarget instanceof Element&&!!event.relatedTarget.closest('.poster-face'))
    }}>
    <button onClick={()=>open(row,railName)} aria-label={item.title} tabIndex={recommend?-1:undefined} className="poster-face">
      <div className="poster-surface">
        {row.entries.length>1?<SeriesCard row={row} eager={eager}/>:<Art item={item} eager={eager}/>}
        <StreamMark item={item}/>
        <div className="poster-copy"><strong className={item.episode==null?'movie-name':''}>{item.title}</strong>
        {timeline&&watching&&inProgress(item)&&<span>{item.episode!=null?code(item)+'  ·  ':''}{clock(item.position)} / {clock(item.duration)}</span>}</div>
        {timeline&&<Timeline item={item} completed/>}
      </div>
    </button>
    {watching&&<button className="hide-watching" aria-label={'Remove '+item.title+' from Continue Watching'} title="Remove from Continue Watching"
      onClick={()=>send('watching',{id:item.id,hidden:true})}><Icon name="close" size={18}/></button>}
    <div className="poster-actions">
      <button aria-label={'Info for '+item.title} onClick={()=>open(row,railName)}><Icon name="info"/><span>Info</span></button>
      <button aria-label={action+' '+item.title} onClick={()=>play(item)}><Icon name="play" size={18}/><span>{action}</span></button>
    </div>
  </article></div>
})

function useHomeTimeline(){
  const device=useHost('device')
  return !!device&&!device.tv&&['windows','macos','linux'].includes(device.platform)
}
export function Rail({name,rows,open,all,focus,first=false,recommend=false}:{name:string;first?:boolean;rows:Row[];open:CardProps['open'];all?:()=>void;focus?:(v?:Video)=>void;recommend?:boolean}) {
  const rail=useRef<HTMLDivElement>(null)
  const library=useHost('library')
  const homeTimeline=useHomeTimeline()
  const visible=rows.slice(0,18)
  const watchingOrder=name==='Continue Watching'?visible.map(r=>library.items[r.entries[0]].id).join(','):undefined
  useLayoutEffect(()=>{
    const strip=rail.current?.firstElementChild
    if(watchingOrder!==undefined&&strip instanceof HTMLElement)resetPosterRow(strip)
  },[watchingOrder])
  const [at,setAt]=useState({left:false,right:false})
  const update=()=>{
    const r=rail.current
    if(!r)return
    const left=r.scrollLeft>6,right=r.scrollLeft+r.clientWidth<r.scrollWidth-6
    setAt(prev=>prev.left===left&&prev.right===right?prev:{left,right})
  }
  useEffect(()=>{
    const r=rail.current
    if(!r)return
    const observer=new ResizeObserver(update)
    observer.observe(r);update()
    return ()=>observer.disconnect()
  },[rows.length])
  if(!rows.length)return null
  function move(sign:number){
    const r=rail.current
    if(!r)return
    const slots=r.firstElementChild!.children
    const step=slots.length>1?(slots[1] as HTMLElement).offsetLeft-(slots[0] as HTMLElement).offsetLeft:0
    const count=step>0?Math.max(1,Math.floor(r.clientWidth*.933/step)):1
    r.scrollBy({left:sign*(step>0?count*step:r.clientWidth*.76),behavior:reduceMotion()?'auto':'smooth'})
  }
  return <section className="rail" data-rail={name} onMouseLeave={()=>focus?.(undefined)}>
    <div className="rail-header"><h2>{name}</h2>
      {all&&<button onClick={all}>See all<Icon name="right" size={15}/></button>}</div>
    <div className="rail-track">
    <div className="scroller" onScroll={update} ref={rail}>
      <div className="poster-strip">
        {visible.map((r,i)=><Poster key={library.items[r.entries[0]].id} row={r} eager={first && i<4} open={open} railName={name} watching={name==='Continue Watching'} timeline={name==='Continue Watching'&&homeTimeline} focus={focus} recommend={recommend}/>)}
        {rows.length>18&&all&&<button className="all-card" onClick={all}>See all</button>}
      </div>
    </div>
    {at.left&&<Tool name="back" style="rail-arrow prev" label="Previous titles" click={()=>move(-1)}/>}
    {at.right&&<Tool name="right" style="rail-arrow next" label="More titles" click={()=>move(1)}/>}
    </div>
  </section>
}

export function Hero({row,open,choose,classic,blocked,preparing}:{row:Row;classic:boolean;blocked:boolean;preparing:boolean;open:CardProps['open'];choose?:(dir:number)=>void}) {
  const library=useHost('library')
  const item=library.items[row.current]
  const details=useFacts(item.id)
  const portrait=usePortraitArtwork()
  const stage=useRef<HTMLElement>(null)
  useTitlePreview(item.id,blocked||preparing||!!item.audioOnly||!!item.stream,stage,true)
  const sample=useSurface()
  const sound=preference('previewSound')!=='Off'
  const start=useRef([0,0])
  const swipe=useRef(false)
  const touchStart=(event:React.TouchEvent)=>{
    const point=event.touches[0];start.current=[point.clientX,point.clientY];swipe.current=false
  }
  const touchEnd=(event:React.TouchEvent)=>{
    if(!event.changedTouches.length)return
    const p=event.changedTouches[0],x=p.clientX-start.current[0],y=p.clientY-start.current[1]
    if(Math.abs(x)>55&&Math.abs(x)>Math.abs(y)*1.3){swipe.current=true;choose?.(x<0?1:-1)}
    else if(y< -52 && Math.abs(x)<36 && start.current[1]<innerHeight*.5){swipe.current=true;open(row)}
  }
  const enter=()=>{if(swipe.current){swipe.current=false;return} open(row)}
  return <section ref={stage} aria-label={item.title} className="hero" onTouchStart={touchStart} onTouchEnd={touchEnd}>
    <Art item={item} kind="hero" featured={details} portrait={portrait}/>
    <div className="hero-shade" onClick={enter}/>
    <div className="hero-info" key={item.id}>
      <div className="hero-title">
        <button className="hero-name" onClick={enter} aria-label={'Details for '+item.title}>
          <span className="kind"><Icon name="play" size={16}/>{item.audioOnly?'Audio':item.episode==null?'Movie':'Series'}</span>
          <TitleName item={item} data={details}/>
        </button>
        <Tool name="play" label={buttonText(item)} click={()=>play(item)} style="round-play" size={27}/>
      </div>
      <div className="summary"><StreamMark item={item}/>{item.episode==null&&!classic?
        [details?.year&&!item.title.endsWith(' '+details.year)?details.year:'',duration(item.duration)||details?.runtime,details?.maturity].filter(Boolean).join('    •    '):
        summary(item,row.entries.length)}</div>
      {details && <div className="hero-online">{[details.genres,details.rating&&'IMDb '+details.rating].filter(Boolean).join('   •   ')}</div>}
      {details?.description&&<p className="hero-description">{details.description}</p>}
      <div className="hero-actions">
        <button data-start className="cta light" onClick={()=>play(item)}><Icon name="play" size={19}/>{buttonText(item)}</button>
        <button className="cta secondary" onClick={enter}><Icon name="info"/>More Info</button>
      </div>
    </div>
    {details?.cast&&<div className="hero-cast">Starring &nbsp; {starring(details.cast)}</div>}
    {sample?.sample&&sample.id===item?.id&&!blocked&&<Tool name={sound?'volume':'muted'}
      label={sound?'Mute preview':'Unmute preview'} style="preview-sound" click={()=>send('setting',{key:'previewSound',index:sound?0:1})}/>}
    {choose&&<div className="hero-next" aria-busy={preparing}><Tool name="right" label="Next title" click={()=>choose(1)}/>{preparing&&<LoadingRing label="Preparing next title"/>}</div>}
  </section>
}

export function SeasonTabs({values,season,select,counts}:{
  values:number[];season:number|null;select:(value:number)=>void;counts?:ReadonlyMap<number,number>
}){
  const tabs=useSelectionLine(season)
  return <div ref={tabs} className="seasons" aria-label="Seasons">
    {values.map(n=>{
      const count=counts?.get(n)
      return <button aria-pressed={season===n} onClick={()=>select(n)} key={n}
        aria-description={count==null?undefined:count+(count===1?' episode':' episodes')}>
        Season {n}{count!=null&&<small className="season-episode-count" aria-hidden="true">{count}</small>}
      </button>
    })}
  </div>
}

export function EpisodeCard({video,data,eager,current,choose}:{
  video:Video;data?:Details|null;eager:boolean;current?:boolean;choose?:(v:Video)=>void
}) {
  const meta=data?.episodes?.find(e=>e.season===video.season&&e.number===video.episode)
  return <button onClick={()=>choose?choose(video):play(video)} className="episode" data-episode={video.id}
    aria-current={current||undefined} aria-label={'Episode '+video.episode+(meta?.title?' '+meta.title:'')}>
    <div className="episode-frame">
      {choose&&!video.stream?<><Still path={'./art/'+video.id+'/card'} priority={eager?'auto':'low'}/><PosterFallback/></>:<Art item={video} eager={eager}/>}
      {!current&&<StreamMark item={video}/>}
      {current&&<b className="episode-current">Current episode</b>}
      <Timeline item={video} completed/>
      <i><Icon name={current?'check':'play'} size={14}/></i>
    </div>
    {meta?.title&&<small>Episode {video.episode}</small>}
    <strong>{meta?.title||'Episode '+video.episode}</strong>
    {meta?.summary&&<span className="episode-summary">{meta.summary}</span>}
    <span className="episode-stamp">{[duration(video.duration),meta?.date].filter(Boolean).join('  ·  ')}</span>
  </button>
}
// Browse the catalogue rows, not the shelves. A show has one row even when
// several episodes are in progress or the title appears in several genres.
function otherTitles(rows:Row[],items:Video[],current:Row){
  const movies:Row[]=[],shows:Row[]=[]
  const limit=12
  const selected=items[current.current]
  for(const row of rows){
    const video=items[row.current]
    if(row===current||video.audioOnly||video.stream||video.id===selected.id||
        (selected.metadataId&&selected.metadataId===video.metadataId))continue
    const group=video.episode==null?movies:shows
    if(group.length<limit)group.push(row)
    if(movies.length===limit&&shows.length===limit)break
  }
  return [{name:'Movies',rows:movies},{name:'Series',rows:shows}].filter(group=>group.rows.length)
}

// The expanded view follows the episode strip. Selecting a title opens its
// details without starting an episode or replacing the current season.
function RecommendedEpisodes({groups,open,titleOnly=false}:{groups:ReturnType<typeof otherTitles>;open:CardProps['open'];titleOnly?:boolean}){
  const {items}=useHost('library')
  const recommended=Array.from({length:Math.max(...groups.map(g=>g.rows.length))},
    (_,index)=>groups.flatMap(group=>group.rows[index]?[group.rows[index]]:[])).flat()
  const titles=useRef<HTMLDivElement>(null)
  const [edges,setEdges]=useState({prev:false,next:false,mid:0})
  function updateOverflow(){
    const list=titles.current
    if(!list)return
    const frame=list.querySelector<HTMLElement>('.episode-frame')
    const box=frame?.getBoundingClientRect()
    const mid=box?box.top-(list.parentElement||list).getBoundingClientRect().top+box.height/2:0
    const prev=list.scrollLeft>2,next=list.scrollWidth-list.clientWidth-list.scrollLeft>2
    setEdges(last=>last.prev===prev&&last.next===next&&Math.abs(last.mid-mid)<.5?last:{prev,next,mid})
  }
  useLayoutEffect(()=>{
    const list=titles.current
    if(!list)return
    updateOverflow()
    let raf=0
    let stop=0
    const settle=()=>{
      stop=performance.now()+380
      cancelAnimationFrame(raf)
      const tick=()=>{
        updateOverflow()
        if(performance.now()<stop)raf=requestAnimationFrame(tick)
      }
      raf=requestAnimationFrame(tick)
    }
    const observer=new ResizeObserver(settle)
    observer.observe(list)
    const frame=list.querySelector('.episode-frame')
    if(frame)observer.observe(frame)
    settle()
    return ()=>{observer.disconnect();cancelAnimationFrame(raf)}
  },[recommended.length])
  function moveTitles(dir:number){
    const list=titles.current
    if(list)list.scrollBy({left:dir*list.clientWidth*.8,behavior:reduceMotion()?'auto':'smooth'})
  }
  function revealFocusedTitle(button:HTMLButtonElement){
    const list=titles.current
    if(!titleOnly||!document.body.matches('[data-device=windows]:not(.tv)')||!list?.contains(button)||!button.matches(':focus-visible')||
      !matchMedia('(hover:hover) and (orientation:landscape) and (min-width:850px)').matches)return
    const card=button.getBoundingClientRect(),view=list.getBoundingClientRect()
    // Correct the changed width without inheriting the rail's smooth scroll or moving the page.
    const shift=card.right>view.right?card.right-view.right+1:card.left<view.left?card.left-view.left-1:0
    if(shift)list.scrollTo({left:list.scrollLeft+shift,behavior:'instant'})
  }
  return <div className="recommend-episodes">
    <div className="rail-track recommend-track" data-prev={edges.prev||undefined} data-next={edges.next||undefined} style={{'--rail-mid':edges.mid+'px'} as React.CSSProperties}><div ref={titles} onScroll={updateOverflow} className="episode-list" data-rail="Recommend">
      {recommended.map((row,i)=>{
        const video=items[row.current]
        return <button key={video.id} className="episode" aria-label={video.title} title={titleOnly?video.title:undefined}
          onFocus={titleOnly?e=>{const button=e.currentTarget;requestAnimationFrame(()=>revealFocusedTitle(button))}:undefined}
          onTransitionEnd={titleOnly?e=>{if(e.target===e.currentTarget&&e.propertyName==='width')revealFocusedTitle(e.currentTarget)}:undefined}
          onClick={()=>open(row,'Recommend')}>
          <div className="episode-frame">
            <Still path={'./art/'+video.id+'/card'} priority={i<3?'auto':'low'}/>
            <MatchedArt id={video.id} role="backdrop"/>
            <PosterFallback/>
            <Timeline item={video} completed/>
            <i><Icon name="info" size={15}/></i>
          </div>
          <strong>{video.title}</strong>
          {!titleOnly&&<span className="episode-stamp">{summary(video,row.entries.length)}</span>}
        </button>
      })}
    </div>
    <div className="recommend-arrows" style={{top:edges.mid}}>
      {edges.prev&&<Tool name="back" style="rail-arrow prev" label="Previous titles" click={()=>moveTitles(-1)}/>}
      {edges.next&&<Tool name="right" style="rail-arrow next" label="More titles" click={()=>moveTitles(1)}/>}
    </div>
    </div>
  </div>
}

function TitleFooter({groups,open,automatic,item,data,expanded,setExpanded}:{
  expanded:boolean;setExpanded:(next:boolean)=>void
  groups:ReturnType<typeof otherTitles>;open:CardProps['open'];automatic:boolean;item:Video;data:Details|null
}){
  const content=useRef<HTMLDivElement>(null)
  const switching=useRef<Animation|null>(null)
  const entering=useRef(false)
  const previousTop=useRef(0)
  const canToggle=!!groups.length&&!automatic
  const show=canToggle&&expanded
  const credits=<MoreDetails id={item.id} data={data} series={item.episode!=null}/>
  useLayoutEffect(()=>{
    const panel=content.current
    if(!panel||!entering.current)return
    entering.current=false
    const animate=!reduceMotion()&&smoothMotion()
    // Reveal the cards even if More was at the bottom of a short phone.
    // Move the title scroller only, leaving the navigation rail in place.
    const sheet=panel.closest<HTMLElement>('.detail')
    if(sheet){
      let top=previousTop.current
      if(show){
        const bottom=panel.querySelector('.episode-list')?.getBoundingClientRect().bottom||0
        const viewport=sheet.getBoundingClientRect().bottom
        top=sheet.scrollTop+Math.max(0,bottom-viewport+8)
      }
      if(animate&&'scrollBehavior' in document.documentElement.style)sheet.scrollTo({top,behavior:'smooth'})
      else sheet.scrollTop=top
    }
    if(animate&&panel.animate){
      switching.current=panel.animate([{opacity:0,transform:'translateY(7px)'},{opacity:1,transform:'none'}],
        {duration:165*motionScale(),easing:'cubic-bezier(.2,.82,.23,1)'})
    }
  },[show])
  useEffect(()=>()=>{switching.current?.cancel()},[])
  if(!groups.length)return credits
  if(automatic)return <section className="recommend-auto" aria-label="Recommend">
    <h2>Recommend</h2>
    <div className="detail-library">
      {groups.map(({name,rows})=><Rail key={name} name={name} rows={rows} open={open} recommend/>)}
    </div>
  </section>
  function toggle(){
    const panel=content.current
    if(!panel)return
    if(!show)previousTop.current=panel.closest('.detail')?.scrollTop||0
    // Commit the click immediately. A cancelled exit animation must never eat input.
    switching.current?.cancel()
    entering.current=true
    setExpanded(!show)
  }
  return <div className={'recommend-switch'+(show?' showing-picks':'')}>
    <button className="recommend-toggle" aria-expanded={show} aria-controls="title-panel" onClick={toggle}>
      {show?'Less':'More'}<Icon name="down" size={14}/>
    </button>
    <div ref={content} id="title-panel">
      {show?<section className="title-extra" aria-label="Recommend">
        <h2>Recommend</h2>
        <RecommendedEpisodes groups={groups} open={open} titleOnly={item.episode==null&&!item.audioOnly&&!item.stream}/>
      </section>:credits}
    </div>
  </div>
}

export function Detail({row,open,back,go,settings,more,cast,castUnavailable,share,shareAt,languages,blocked}:{
  row:Row;open:CardProps['open'];back:()=>void;go:(tab:Tab)=>void;settings:()=>void;more:()=>void
  cast?:()=>void;castUnavailable?:string;share?:()=>void;shareAt:'header'|'actions'|'rail'
  languages:(kind:StreamKind)=>void;blocked:boolean
}) {
  const library=useHost('library')
  const item=library.items[row.current]
  const data=useFacts(item.id)
  const [season,setSeason]=useState(item.season)
  const [expanded,setExpanded]=useState(false)
  const entries=row.entries.map(i=>library.items[i])
  const seasons=[...new Set(entries.map(v=>v.season))].filter(s=>s!=null)
  const [page,setPage]=useState(24)
  const rail=useRef<HTMLDivElement>(null)
  const portrait=usePortraitArtwork()
  const sheet=useRef<HTMLDivElement>(null)
  usePullToClose(sheet,back)
  const focusPreview=useTitlePreview(item.id,blocked||!!item.audioOnly||!!item.stream,sheet)
  const preview=(id:number)=>focusPreview(entries.some(v=>v.id===id&&!v.stream)?id:0)
  const sample=useSurface()?.sample
  const sound=preference('previewSound')!=='Off'
  const streams=useStreams(item.id)
  const extended=moreAvailable(data)
  const selected=entries.filter(v=>v.season===season)
  const device=useHost('device')
  useWheelScroll(sheet,device?.platform==='windows')
  const wide=seasons.length>0&&(device?.tv||device?.platform==='windows'||device?.platform==='macos'||device?.platform==='linux')
  const pinned=wide?entries.find(v=>library.scenes?.[v.id]!=null)?.id:undefined
  const [artMissing,setArtMissing]=useState(false)
  useLayoutEffect(()=>{
    if(extended||item.audioOnly)return
    // Existing artwork loaders hide a failed image and may replace it on
    // retry. Observe the hero only, without starting another artwork request.
    const art=sheet.current?.querySelector('.detail-art,.series-art')
    if(!art)return
    const update=()=>setArtMissing(!art.querySelector('img.art:not([hidden])'))
    const changes=new MutationObserver(update)
    changes.observe(art,{childList:true,subtree:true,attributes:true,attributeFilter:['hidden']})
    update()
    return ()=>changes.disconnect()
  },[extended,item.audioOnly,wide])
  const suggestions=useMemo(()=>item.audioOnly?[]:otherTitles(library.rows,library.items,row),[item.audioOnly,library.rows,library.items,row])
  const automatic=!!suggestions.length&&!extended&&artMissing
  useEffect(()=>{autoFocusElement('[data-detail-play]')},[])
  useEffect(()=>{ if (rail.current) rail.current.scrollLeft=0;setPage(24) },[season])
  // Keep the toolbar with the poster as a phone scrolls past the title.
  // Otherwise Close and Cast can slide over a long name or the Play row.
  const followTitle=portrait&&!seasons.length&&suggestions.length>0
  const artwork=<div className="detail-art"><Art item={item} kind="hero" portrait={portrait}/><div/></div>
  const showPicks=expanded&&suggestions.length>0&&!automatic
  const tools=<>
    <div className="detail-tools detail-top">
      <header className="detail-head"><Tool name="close" label="Close details" click={back}/>
      <div>
        {sample&&!blocked&&<Tool name={sound?'volume':'muted'} label={sound?'Mute preview':'Unmute preview'} style="preview-sound"
          click={()=>send('setting',{key:'previewSound',index:sound?0:1})}/>}
        {share&&shareAt==='header'&&<Tool name="forwardShare" label="Share" click={share}/>}
        {cast&&<Tool name="cast" label="Cast" click={cast} unavailable={castUnavailable}/>}
        {(seasons.length>0||!(device?.tv||device?.platform==='windows'))&&<Tool name="more" label="More options" click={more}/>}<Tool name="settings" label="Settings" click={settings}/></div></header>
    </div>
    <div className="detail-tools detail-side">
      <aside className="detail-nav">
        {(['Search','Home'] as Tab[]).map((t,i)=><Tool key={t} name={['search','home'][i]} label={t} click={()=>go(t)}/>)}
        {share&&shareAt==='rail'&&<Tool name="forwardShare" label="Share" click={share}/>}
      </aside>
    </div>
  </>
  return <div className={'detail'+(wide?' series widescreen':seasons.length?' series':' film')+
    (extended?' with-info':suggestions.length?' with-picks':'')+(automatic?' no-art':'')+(showPicks?' picks-open':'')}
    data-movie-layout={item.episode==null&&!item.audioOnly&&!item.stream||undefined} ref={sheet}>
    {!seasons.length&&<div className="film-backdrop">{artwork}</div>}
    {!followTitle&&tools}
    <div className="title-viewport"><div className="title-stage">
    {followTitle&&tools}
    {wide&&!item.stream?<SeriesArt id={item.id} pinned={pinned} time={pinned?library.scenes?.[pinned]:undefined}>
      {!pinned&&<MatchedArt id={item.id} role="backdrop"/>}
    </SeriesArt>:
      seasons.length?artwork:null}
    <div className="detail-copy">
      <StreamMark item={item}/>
      <TitleName item={item} data={data} textOnly={item.episode==null&&!item.audioOnly&&!item.stream}/>
      <TitleInfo item={item} count={entries.length} seasons={seasons.length} streams={streams} data={data}/>
      {item.episode==null&&!item.audioOnly&&<Timeline item={item} completed reserve={!item.stream}/>}
      <div className="detail-actions">
        <button className="cta light" data-detail-play onClick={()=>play(item)}><Icon name="play" size={19}/>{buttonText(item)}</button>
        <TitleReactions key={item.id} id={item.id} title={item.title}/>
        {share&&shareAt==='actions'&&<Tool name="forwardShare" style="title-share" label="Share" size={20} click={share}/>}
      </div>
      {device?.inspect&&!item.audioOnly&&(item.stream&&!streams?.audio.length&&!streams?.subtitles.length?
        <p className="stream-tracks-note">Play to detect audio and subtitles.</p>:
        <LanguageBar streams={streams} open={languages}/>)}
    </div>
    {!!seasons.length&&<section className="episodes">
      <div className="episode-header">{wide&&<h2>Episodes</h2>}
      <SeasonTabs values={seasons} season={season} select={setSeason}/></div>
      <div className="episode-list" key={season} ref={rail} onMouseOver={e=>{
        const id=(e.target as HTMLElement).closest<HTMLElement>('.episode')?.dataset.episode
        if(id)preview(Number(id))
      }} onFocus={e=>{
        const next=e.target.closest('.episode')
        if(next){
          e.currentTarget.querySelector('[data-recent]')?.removeAttribute('data-recent')
          next.setAttribute('data-recent','')
          preview(Number(next.getAttribute('data-episode')))
        }
      }}>
        {selected.slice(0,page).map((v,i)=><EpisodeCard key={v.id} eager={i<3} video={v} data={data}/>)}
        {page<selected.length && <button className="all-card" onClick={()=>setPage(page+24)}>More episodes</button>}
      </div>
    </section>}
    </div></div>
    <TitleFooter expanded={expanded} setExpanded={setExpanded} groups={suggestions} open={open} automatic={automatic} item={item} data={data}/>
  </div>
}

export function Deck({at,move,open,shelves}:{shelves:{title:string;rows:number[]}[];at:[number,number];move:(dy:number,dx:number)=>void;open:CardProps['open']}) {
  const {items,rows}=useHost('library')
  const [y,x]=at, shelf=shelves[y]
  const watching=useHomeTimeline()&&shelf.title==='Continue Watching'
  const next=shelves[y+1]
  const row=rows[shelf.rows[x]]
  const v=items[row.current]
  const details=useFacts(v.id)
  const direction=useRef([y,x])
  const [oldY,oldX]=direction.current
  useEffect(()=>{direction.current=[y,x];autoFocusElement('[data-deck]',true)},[y,x])
  return <section className="deck">
    <div className={'deck-page '+(oldY<y?'slide-up':oldY>y?'slide-down':'')}>
      <h2>{shelf.title}</h2>
      <div className="deck-line">
        {x>0 && <button className="deck-before" onClick={()=>move(0,-1)} aria-label="Previous title"><Art item={items[rows[shelf.rows[x-1]].current]}/></button>}
        <button className="deck-focus" data-deck onClick={()=>open(row,shelf.title)}><Art item={v} kind="hero"/><StreamMark item={v}/><h1 key={v.id} className={v.episode==null?'movie-name':''}>{v.title}</h1>{watching&&<Timeline item={v}/>}</button>
        <div className={'deck-after '+(x<oldX?'from-left':'from-right')}>
          {shelf.rows.slice(x+1,x+5).map((ri,i)=><button key={ri} onClick={()=>move(0,i+1)} aria-label={items[rows[ri].current].title}><Art item={items[rows[ri].current]} eager={i<3}/><StreamMark item={items[rows[ri].current]}/><strong className={items[rows[ri].current].episode==null?'movie-name':''}>{items[rows[ri].current].title}</strong></button>)}
        </div>
      </div>
      <div className="deck-meta">
        <b>{[summary(v,row.entries.length),watching&&inProgress(v)&&duration(v.duration-v.position)+' left',details?.year,details?.rating&&'IMDb  '+details.rating].filter(Boolean).join('  •  ')}</b>
        {details?.description&&<p>{details.description}</p>}
        {details?.cast&&<p className="cast">Starring &nbsp; {starring(details.cast)}</p>}
      </div>
      {next&&<div className="deck-below"><h2>{next.title}</h2><div>{next.rows.slice(0,6).map((i,col)=><button key={i} onClick={()=>move(1,col)} aria-label={items[rows[i].current].title}><Art item={items[rows[i].current]}/><StreamMark item={items[rows[i].current]}/></button>)}</div></div>}
    </div>
  </section>
}
