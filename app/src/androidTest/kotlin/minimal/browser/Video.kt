package minimal.browser

import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import minimal.browser.ui.MainActivity
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** Temporary: what stops videos? */
@RunWith(AndroidJUnit4::class)
class Video {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val automation = instrumentation.uiAutomation
    private val app = instrumentation.targetContext.applicationContext as App
    private val core get() = app.core

    private fun eval(js: String): String {
        val latch = CountDownLatch(1)
        var result = ""
        onMain { app.browser.current?.current?.view?.evaluateJavascript(js) { result = it; latch.countDown() } }
        latch.await(10, TimeUnit.SECONDS)
        return result
    }

    private fun screenshot(name: String) {
        val folder = File(instrumentation.targetContext.getExternalFilesDir(null), "screenshots").apply { mkdirs() }
        val full = automation.takeScreenshot() ?: return
        val small = Bitmap.createScaledBitmap(full.copy(Bitmap.Config.ARGB_8888, false), full.width / 3, full.height / 3, true)
        File(folder, "$name.jpg").outputStream().use { small.compress(Bitmap.CompressFormat.JPEG, 60, it) }
    }

    /** Gives the player a video of our own where the server refuses one. */
    private val fake = """(()=>{
        const start=performance.now(),log=[];window.__log=log;const say=t=>log.push(((performance.now()-start)/1000).toFixed(1)+' '+t);
        const wrong=o=>o&&typeof o==='object'&&o.playabilityStatus&&o.playabilityStatus.status!=='OK';
        const mend=o=>{say('mended '+o.playabilityStatus.status+' '+Object.keys(o).join());
            o.playabilityStatus={status:'OK',playableInEmbed:true,miniplayer:{miniplayerRenderer:{playbackMode:'PLAYBACK_MODE_ALLOW'}},contextParams:'Q0FFU0FnZ0M='};
            o.streamingData={expiresInSeconds:'21540',formats:[{itag:18,url:'https://rr1---sn-4g5e6nsz.googlevideo.com/videoplayback?expire=1999999999&ei=a&ip=1.2.3.4&id=o-a&itag=18&source=youtube&requiressl=yes&mime=video%2Fmp4&dur=60&lmt=1&c=MWEB&sig=x',
                mimeType:'video/mp4; codecs="avc1.42001E, mp4a.40.2"',bitrate:94000,width:640,height:360,lastModified:'1700000000000000',quality:'medium',fps:15,qualityLabel:'360p',projectionType:'RECTANGULAR',audioQuality:'AUDIO_QUALITY_LOW',approxDurationMs:'60000',audioSampleRate:'44100',audioChannels:1}]};
            o.videoDetails=o.videoDetails||{videoId:'aqz-KE-bpKQ',title:'Test',lengthSeconds:'60',channelId:'UCSMOQeBJ2RAnuFungnQOxLg',isOwnerViewing:false,shortDescription:'',isCrawlable:true,thumbnail:{thumbnails:[{url:'https://i.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg',width:480,height:360}]},allowRatings:true,viewCount:'1',author:'Test',isPrivate:false,isUnpluggedCorpus:false,isLiveContent:false};
            o.playerConfig=Object.assign({},o.playerConfig,{audioConfig:{loudnessDb:0,perceptualLoudnessDb:-14,enablePerFormatLoudness:true,muteOnStart:true},mediaCommonConfig:{dynamicReadaheadConfig:{maxReadAheadMediaTimeMs:120000,minReadAheadMediaTimeMs:15000,readAheadGrowthRateMs:1000}}})};
        const walk=(o,d)=>{if(!o||typeof o!=='object'||d>4)return o;if(wrong(o))mend(o);else for(const k in o)walk(o[k],d+1);return o};
        let value;Object.defineProperty(window,'ytInitialPlayerResponse',{configurable:true,enumerable:true,get(){return value},set(v){value=walk(v,0)}});
        const parse=JSON.parse;JSON.parse=function(...a){return walk(parse.apply(this,a),0)};
        const json=Response.prototype.json;Response.prototype.json=function(){return json.call(this).then(o=>walk(o,0))};
        const p=HTMLMediaElement.prototype,play=p.play;
        p.play=function(){say('play() muted='+this.muted+' active='+navigator.userActivation?.isActive+'/'+navigator.userActivation?.hasBeenActive);const r=play.call(this);r&&r.then(()=>say('playing'),e=>say('refused: '+e.name+' '+e.message.slice(0,90)));return r};
        for(const n of ['load','pause']){const f=p[n];p[n]=function(){say(n+'()');return f.call(this)}}
        for(const n of ['pointerup','click'])addEventListener(n,e=>say(n+' '+(e.target.className?.toString().slice(0,60)||e.target.tagName)),true);
        addEventListener('error',e=>say('error '+(e.message||e.target.error?.message||e.target.src)),true);
        for(const n of ['loadedmetadata','playing','waiting','stalled'])document.addEventListener(n,e=>say('event '+n),true);
        const w=window.android?.webview;if(w){const g=w.getExperimentalMediaIntegrityTokenProvider,mode='MODE';
            const given={requestToken(...a){say('requestToken '+JSON.stringify(a).slice(0,60));return mode==='token'?new Promise(()=>{}):new Promise(r=>setTimeout(()=>{say('token');r('dG9rZW4')},mode==='slow'?8000:50))}};
            w.getExperimentalMediaIntegrityTokenProvider=function(...a){say('integrity '+JSON.stringify(a));
            if(mode==='never')return new Promise(()=>{});
            if(mode==='token'||mode==='slow'||mode==='quick')return Promise.resolve(given);
            const r=g.apply(this,a);r.then(x=>say('integrity given'),e=>say('integrity refused '+e.mediaIntegrityErrorName+' '+e.message));return r}}else say('no integrity')
    })()"""

    private val look = """(()=>{const v=document.querySelector('video'),p=document.querySelector('.html5-video-player');
        const r=v?.getBoundingClientRect();
        return JSON.stringify({url:location.href,
        video:v&&{paused:v.paused,ready:v.readyState,net:v.networkState,at:v.currentTime,muted:v.muted,error:v.error?.message,src:v.src.slice(0,60),rect:[r.x,r.y,r.width,r.height]},
        player:p?.className,log:(window.__log||[]).splice(0).slice(0,60),
        text:document.body?.innerText.slice(0,160)})})()"""

    private fun tapPlayer() {
        val (x, y) = onMain {
            val view = app.browser.current!!.current!!.view
            val at = IntArray(2).also(view::getLocationOnScreen)
            at[0] + view.width / 2f to at[1] + view.width * 0.42f
        }
        val down = SystemClock.uptimeMillis()
        for ((action, delay) in listOf(MotionEvent.ACTION_DOWN to 0L, MotionEvent.ACTION_UP to 60L)) {
            SystemClock.sleep(delay)
            val e = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, x, y, 0).apply { source = InputDevice.SOURCE_TOUCHSCREEN }
            automation.injectInputEvent(e, true)
            e.recycle()
        }
    }

    private fun player(name: String, url: String, rules: String = "", mode: String = "", trusted: Boolean = false, search: Boolean = false) {
        minimal.browser.web.Hooks.script = fake.replace("MODE", mode)
        core.setRulesText(rules)
        core.set("trusted", "youtube.com", if (trusted) true else null)
        app.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).setClass(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        if (search) { Thread.sleep(7_000); tapPlayer() }
        for ((step, time) in listOf(5_000L, 5_000L, 6_000L).withIndex()) {
            if (step == 2) tapPlayer()
            Thread.sleep(time)
            report(name, "${step + 1} ${eval(look)}")
            screenshot("$name-${step + 1}")
        }
        onMain {
            for (e in app.browser.current!!.current!!.record.log.toList()) if (e.blocked) report(name, "blocked ${e.kind} ${e.url.take(160)} ${e.reason?.text}")
            app.browser.run { tabs.toList().forEach { close(it) } }
        }
        Thread.sleep(500)
    }

    /** What does the player do if the attestation takes long? And the one for computers and tablets? */
    @Test fun players() {
        app.startActivity(Intent(Intent.ACTION_MAIN).setClass(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        Thread.sleep(3000)
        val done = CountDownLatch(1)
        onMain { app.updateLists(true) { done.countDown() } }
        done.await(180, TimeUnit.SECONDS)
        core.compile()
        minimal.browser.web.Hooks.video = instrumentation.context.assets.open("video.mp4").readBytes()
        val m = "https://m.youtube.com/watch?v=aqz-KE-bpKQ"
        val w = "https://www.youtube.com/watch?v=aqz-KE-bpKQ"
        val s = "https://m.youtube.com/results?search_query=big+buck+bunny"
        player("new", m)
        if (minimal.browser.web.supports(androidx.webkit.WebViewFeature.WEBVIEW_MEDIA_INTEGRITY_API_STATUS)) {
            player("quick", m, mode = "quick")
            player("never", m, mode = "never")
            player("token", m, mode = "token")
            player("slow", m, mode = "slow")
            player("search-never", s, mode = "never", search = true)
            player("search-token", s, mode = "token", search = true)
        }
        player("desktop", w, rules = "desktop-site: youtube.com true")
        player("desktop-unfiltered", w, rules = "desktop-site: youtube.com true", trusted = true)
        // Like a tablet.
        minimal.browser.web.UserAgent.run { javaClass.getDeclaredField("mobile").apply { isAccessible = true }.set(this, "") }
        player("tablet-m", m)
        player("tablet-www", w)
        player("tablet-unfiltered", w, trusted = true)
    }

    /** Only watches. */
    private val watch = """(()=>{
        const start=performance.now(),log=[];window.__log=log;const say=t=>log.push(((performance.now()-start)/1000).toFixed(1)+' '+t);
        const p=HTMLMediaElement.prototype,play=p.play;
        p.play=function(){say('play() muted='+this.muted+' active='+navigator.userActivation?.isActive+'/'+navigator.userActivation?.hasBeenActive);const r=play.call(this);r&&r.then(()=>say('playing'),e=>say('refused: '+e.name+' '+e.message.slice(0,90)));return r};
        addEventListener('error',e=>say('error '+(e.message||e.target.error?.message||e.target.src)),true);
        addEventListener('unhandledrejection',e=>say('rejection '+e.reason));
        for(const n of ['loadedmetadata','playing','waiting','stalled','pause'])document.addEventListener(n,e=>say('event '+n),true);
        const add=MediaSource.prototype.addSourceBuffer;MediaSource.prototype.addSourceBuffer=function(t){say('buffer '+t);const b=add.call(this,t);b.addEventListener('error',()=>say('buffer error'));let n=0;b.addEventListener('updateend',()=>{if(n++<2)say('appended to '+t.slice(0,9)+' '+(b.buffered.length?b.buffered.end(0):0))});return b};
        const w=window.android?.webview,mode='MODE';if(w){const g=w.getExperimentalMediaIntegrityTokenProvider;
            w.getExperimentalMediaIntegrityTokenProvider=function(...a){say('integrity');
            if(mode==='never')return new Promise(()=>{});
            if(mode==='token')return Promise.resolve({requestToken(){say('requestToken');return new Promise(()=>{})}});
            const r=g.apply(this,a);r.then(x=>say('integrity given'),e=>say('integrity refused '+e.mediaIntegrityErrorName));return r}}
    })()"""

    private val state = """(()=>{const v=document.querySelector('video'),p=document.querySelector('#movie_player,.html5-video-player'),t=f=>{try{return f()}catch(e){return String(e)}};
        const r=t(()=>p.getPlayerResponse());
        return JSON.stringify({url:location.href.slice(0,70),
        video:v&&{paused:v.paused,ready:v.readyState,at:v.currentTime,muted:v.muted,error:v.error?.message,src:v.src.slice(0,24)},
        status:r?.playabilityStatus?.status||r,reason:r?.playabilityStatus?.reason,sabr:!!r?.streamingData?.serverAbrStreamingUrl,state:t(()=>p.getPlayerState()),
        debug:t(()=>p.getDebugText()).slice(0,900),
        net:performance.getEntriesByType('resource').filter(e=>/googlevideo|jnn-pa|youtubei.v1.(player|get_watch|next|att)/.test(e.name)).slice(0,14).map(e=>new URL(e.name).pathname.slice(0,40)+' '+e.responseStatus+' '+e.decodedBodySize+' '+Math.round(e.startTime)+'+'+Math.round(e.duration)),
        log:(window.__log||[]).splice(0).slice(0,50),text:document.body?.innerText.replace(/\s+/g,' ').slice(0,140)})})()"""

    /** Real playback, as far as YouTube lets this machine. */
    @Test fun real() {
        app.startActivity(Intent(Intent.ACTION_MAIN).setClass(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        Thread.sleep(3000)
        val done = CountDownLatch(1)
        onMain { app.updateLists(true) { done.countDown() } }
        done.await(180, TimeUnit.SECONDS)
        core.compile()
        class Case(val name: String, val mode: String = "", val integrity: Boolean = false, val rules: String = "", val trusted: Boolean = false)
        val cases = listOf(
            Case("new"), Case("old", integrity = true), Case("never", "never"), Case("token", "token"),
            Case("unfiltered", trusted = true), Case("autoplay", rules = "no-autoplay: youtube.com false"),
        )
        for (round in 1..4) for (case in cases) {
            val name = "real-${case.name}-$round"
            minimal.browser.web.Hooks.script = watch.replace("MODE", case.mode)
            minimal.browser.web.Hooks.integrity = case.integrity
            core.setRulesText(case.rules)
            core.set("trusted", "youtube.com", if (case.trusted) true else null)
            report("stream", "--- $name")
            app.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://m.youtube.com/watch?v=aqz-KE-bpKQ")).setClass(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            Thread.sleep(9_000)
            report(name, "1 ${eval(state)}")
            if (round == 1) screenshot("$name-1")
            tapPlayer()
            Thread.sleep(6_000)
            report(name, "2 ${eval(state)}")
            if (round == 1) screenshot("$name-2")
            onMain { app.browser.run { tabs.toList().forEach { close(it) } } }
            Thread.sleep(300)
        }
    }

    private val ask = """(()=>{window.__r=[];const say=(n,x)=>__r.push(n+': '+x);
        const u='https://rr1---sn-4g5e6nsz.googlevideo.com/videoplayback?expire=1999999999&id=o-a&itag=18&source=youtube&requiressl=yes&mime=video%2Fmp4&c=MWEB&sig=x&alr=yes';
        const go=(n,u,o)=>fetch(u,o).then(r=>say(n,r.status+' '+r.type+' '+r.headers.get('content-type')),e=>say(n,e));
        go('get',u);go('post',u,{method:'POST',body:new Uint8Array([120,0])});go('nocors',u,{mode:'no-cors'});go('204','https://rr1---sn-4g5e6nsz.googlevideo.com/generate_204');
        go('204 nocors','https://rr1---sn-4g5e6nsz.googlevideo.com/generate_204',{mode:'no-cors'});
        go('image','https://i.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg');
        go('own','/youtubei/v1/guide?prettyPrint=false',{method:'POST',headers:{'content-type':'application/json'},body:'{}'});
        go('waa','https://jnn-pa.googleapis.com/${'$'}rpc/google.internal.waa.v1.Waa/GenerateIT',{method:'POST',headers:{'content-type':'application/json+protobuf','x-goog-api-key':'x','x-user-agent':'grpc-web-javascript/0.1'},body:'[]'});
        return 1})()"""

    /** What do the servers of the videos answer, with and without our change of a header? */
    @Test fun servers() {
        app.startActivity(Intent(Intent.ACTION_MAIN).setClass(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        Thread.sleep(3000)
        for (own in listOf(true, false)) {
            if (!own) {
                if (!minimal.browser.web.supports(androidx.webkit.WebViewFeature.CUSTOM_REQUEST_HEADERS)) return
                onMain { androidx.webkit.ProfileStore.getInstance().getOrCreateProfile("Default").clearAllCustomHeaders() }
            }
            app.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://m.youtube.com/watch?v=aqz-KE-bpKQ")).setClass(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            Thread.sleep(12_000)
            eval(ask)
            Thread.sleep(6_000)
            report("servers", "header changed=$own ${eval("JSON.stringify(window.__r)")}")
            onMain { app.browser.run { tabs.toList().forEach { close(it) } } }
        }
    }
}
