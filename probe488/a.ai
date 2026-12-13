%!PS
% tunnel: a warp tunnel of rings rushing at you (ported from twiddle's
% l_tunnel). The energy sets how fast the rings rush and twist; the tunnel
% sways with the bass; every beat flashes every ring and launches a bright
% ring from the far end, both as bright as the beat is loud, the ring's
% light fading as it comes near (#530); every 16 beats the rings change
% shape (square, hexagon, triangle, circle); the energy lights the rings,
% and a soft passage burns dimmer than a loud one. In silence the tunnel eases to a stop (pkaudio's windphase): a
% still picture, and the host sleeps.
%
% Reads (docs/audio.md): audio.level, audio.band.0-2 (the bass), and
% pkaudio's beats (from the bands and onsets).
%
% A movie is a pure function of its time and the recorded past, so the rings
% keep no state. The tunnel's travel is the energy integrated over time
% (pkaudio's audiophase): it runs fast when the music is loud, slowly when
% it is soft, and eases to a stop in a quiet. A ring is launched every 0.2 of
% travel (a fifth of a second at a middling level) and at each beat (n
% audiobeattime, the travel then from audiophaseat), and its depth is how
% far the tunnel has travelled since. A beat's ring from before a silence
% flies on unlit in the panel, and is gone in the menu bar, when the music
% comes back (see /bph). pkaudio's beat count (`16
% audiopattern`) changes the shape, every ring at once.
%
% /Compact 1 (the menu bar): the three nearest rings, thin and white, shaded
%   by opacity (a beat's ring bright). At 1x (a device pixel a unit, as the
%   40 by 20 bar is on a 1x screen; tnfine) three things keep the rings from
%   breaking up after the host's template conversion (#584): the stroke is
%   1.3 pixels, so a slanted side keeps a lit pixel in each column instead
%   of a dotted line; a ring fades in only as it stands 1.5 to 3 pixels
%   inside the ring drawn outside it, so nested rings do not run together
%   into moire; and the top and bottom two rows of pixels draw a ring
%   fainter, so a side clipped by the edge is not a bright bar. At 2x the
%   menu bar, and the panel, draw as before.
% /Compact 0 (the panel): ice-blue rings on dark, beats in near-white, and a
%   light at the far end on each beat. The tunnel is full from the first
%   sound, its rings set going from the rest picture (#432) and coming up
%   to the music's brightness and sway over 0.3 s (#471). When the sound
%   stops, the same rings coast to a stop and dim to a resting brightness,
%   the beats' rings losing their light, and the panel holds that picture
%   until the sound comes back (no second set of resting rings to cut or
%   fade to, #384); then those rings fly on, unlit, as they stood (#432).
%
% Cost (psanim bench over the fixture, Apple M4, median a frame): panel
% 0.4 ms, compact 0.07 ms, well inside the 33 ms of the declared 30 fps. A
% quiet frame reads only steady things (held levels, audioquiet, quietsince,
% the beat count and times, and the stopped phases), so the host sleeps. The timing is of the engine; it was not timed inside the
% macOS host.
% /Aspect (the panel's width over its height, 2 by default; a host's full
%   screen passes the screen's): the panel is that shape (pkaudio's
%   vizsize); the rings are sized by its short side and sway across all of
%   it. A panel wider than 2:1 is filled as a 2:1 panel as wide would be,
%   its top and bottom cut off (#435): the rings, round and not stretched,
%   are sized by half the width and sway across all of it, so the tunnel
%   reaches the sides as at 2:1, while they sway up and down by the panel's
%   own height, so the far end stays in it. 2:1 and narrower are as before.
%   The menu bar keeps 40 by 20.
% Signals: fixture/music.csv
/Compact 0 param /compact exch def
/Gate 0.08 param /gate exch def        % levels at or below this rest
/Aspect 2 param /shape exch def        % the panel's width over its height
/pkaudio use
compact 1 eq
  { << /Size [40 20] /Duration 60 /FPS 30 /Background /transparent /Title (Audio visualizer: tunnel) >> animation }
  { << /Size shape 180 vizsize /Duration 60 /FPS 30 /Background [0.02 0.03 0.06] /Title (Audio visualizer: tunnel) >> animation }
ifelse
<< /Gate gate >> audiorules

/tnfar 4.5 def          % where rings are launched, and the nearest they are drawn
/tnevery compact 1 eq { 0.4 } { 0.2 } ifelse def   % a ring every this much travel, beats aside
/tnspeed 1.8 def        % depth for each unit of travel
/tnbase 0.3 def /tnk 1.2 def    % travel a second: 0.3 + 1.2 x the level
/tnsides [ 4 6 3 0 ] def                % 0 is a circle
/tnh height width 2 div max def         % the tunnel's height: the panel's, or a 2:1 panel's as wide if taller (#435)
/tnr0 width tnh min 0.3 mul def         % radius of a ring at depth 1
/tnswx width tnh 2 mul min def          % how far across the rings sway: the width, at most 2:1's
/tnrmin compact 1 eq { 1.8 } { 3 } ifelse def   % smaller than this is not worth drawing
/tnrmax width tnh add 0.6 mul def       % bigger than this is past the screen

% Energy and bass, 0 to 1, from a level and from a band; nothing at or below
% the gate. 1 where there is sound to move the tunnel (0 below the gate,
% so silence stops it dead).
/tnenergy { dup gate gt { 0.4 sub 0.5 div 0 max 1 min dup mul } { pop 0 } ifelse } def
/tnon { gate sub 0.06 div 0 max 1 min } def

% z lit twist sway  ring  -     (twist and sway in radians; z is the depth)
%   one ring: a polygon whose size is 1/z, off the centre by the sway
%   (more the farther it is), brighter the nearer it is, and beats brighter.
/ring {
  /rsw exch def /rtw exch def /rlit exch tnkick max def /rz exch def
  /rr tnr0 rz div def
  rr tnrmin lt rr tnrmax gt or not {
    /rf rz tnfar div def
    /rcx width 2 div  tnswx tnamp mul  rsw 0.9 rz mul add 57.2958 mul sin  mul rf mul add def
    /rcy height 2 div height tnamp 0.8 mul mul  0.8 rsw mul 0.7 rz mul add 57.2958 mul cos  mul rf mul add def
    /rnear 0.9 rz div 1 min def
    /rv 0.1 0.55 rnear mul add 0.7 rlit mul rnear sqrt mul add 1 min tnfade mul def
    compact 1 eq {
      /ra rv 0.7 mul 0.3 add  rr tnrmin sub 2 div 0 max 1 min mul  tnalpha mul def
      % at 1x a ring fades in from 1.5 to 3 pixels inside the last one drawn
      tnfine { /ra ra  tnprevr rr sub 1.5 sub 1.5 div 0 max 1 min  mul def } if
      1 setgray ra setalpha  tnfine { 1.3 } { 1 } ifelse setlinewidth
    } {
      0.56 0.62 0.55 rlit mul sub rv sethsbcolor 1 0.9 rlit mul add setlinewidth
    } ifelse
    /tndrawn tndrawn 1 add def
    /rpath {
    newpath
    tnsides0 0 eq {
      rcx rcy rr 0 360 arc
    } {
      /rrot rtw 0.35 rz mul add 57.2958 mul def
      0 1 tnsides0 1 sub {
        /rj exch def
        rrot rj 360 tnsides0 div mul add dup cos rr mul rcx add exch sin rr mul rcy add
        rj 0 eq { moveto } { lineto } ifelse
      } for
      closepath
    } ifelse
    } def
    tnfine {
      % the middle rows at the ring's opacity, the second row in from the
      % top and the bottom at 0.6 of it, the edge rows at a quarter
      tnedges {
        gsave aload pop ra mul setalpha rectclip rpath stroke grestore
      } forall
    } { rpath stroke } ifelse
    /tnprevr rr def
  } if
} def
/tnedges [ [0 2 width height 4 sub 1] [0 1 width 1 0.6] [0 height 2 sub width 1 0.6]
           [0 0 width 1 0.25] [0 height 1 sub width 1 0.25] ] def

/tnalpha 1 def          % the menu bar's rings' opacity, times this
/tnkick 0 def           % every ring's flash on a beat (tnmoving's), 0 at rest

% t tnbloud v: how loud the beat at movie time t was, 0.3 to 1: its beat
% ring's light, and the flash of every ring, are that much of full (#530),
% so a soft passage's beats are soft. A reading at a fixed time, so a
% quiet frame may ask.
/tnbloud { /audio.level exch signalat 0.2 sub 0.5 div 0.3 max 1 min } def

% The tunnel at rest: a still picture (three rings in the menu bar). The
% panel draws it only with no feed, or before any sound.
/tnlife tnfar 0.05 sub tnspeed div def   % travel from launch to the nearest drawn
/tnrestrings {
  compact 1 eq
    { [ 0.7 1.3 2.2 ] { 0 0 0 ring } forall }
    { % the grid's rings as they stand before any travel (tnmoving at a
      % phase of 0), nearest first, so the first sound sets this very
      % picture going (#432)
      tnlife tnevery div floor cvi -1 0 {
        tnevery mul tnspeed mul tnfar exch sub 0 0 0 ring
      } for }
  ifelse
} def
/tnrest {
  % the panel's sway is the quiet's (tnmoving with no bass), so the first
  % sound eases out of this very picture (#471)
  /tnfade 0.5 def  /tnamp compact 1 eq { 0.06 } { 0.04 } ifelse def
  /tndrawn 0 def /tnprevr 1.0e9 def
  tnrestrings
} def

% The tunnel in motion. In the panel it also draws the quiet: the rings
% coast to a stop over the quiet hold (windphase), dimming no further than
% the rest's brightness while the beats' rings lose their light, and once
% audioquiet turns true it is drawn as it was at that moment (tnt, tnu), from
% steady reads only, so the picture holds still and the host sleeps (#384).
/tnmoving {
  % the panel's rise (#471): 0 on the first frame of sound, after the rest
  % or a quiet, and 1 three tenths of a second later, eased in and out.
  % Over it the rings' brightness, sway and light come up from the rest's,
  % and so do the beats' rings and the light at the far end, instead of
  % jumping on that frame. 1 in a quiet (and in the menu bar), so a quiet
  % frame is drawn as before the rise was added.
  /tnup compact 0 eq tnq not and
    { 0.3 audiorise dup dup mul exch 2 mul 3 exch sub mul } { 1 } ifelse def
  % rings go dark as the sound dies, and burn brighter the louder it is
  % (#530): a held level of 0.2 or less lights them at 0.6 of full, one of
  % 0.6 or more at full
  /tnfade tnheld 4 mul 1 min  tnheld 0.2 sub 0.4 div 0 max 1 min 0.4 mul 0.6 add  mul def
  compact 0 eq { /tnfade tnfade 0.5 max def } if   % the panel's: as far as the rest
  /tnamp 0.04 0.1  0 4 0.04 bandheld 1 4 0.04 bandheld max 2 4 0.04 bandheld max  mul add def
  tnup 1 lt {
    /tnfade tnfade 0.5 sub tnup mul 0.5 add def
    /tnamp tnamp 0.04 sub tnup mul 0.04 add def
  } if
  /ph /audio.level tnbase tnk windphase def
  /hrun /audio.level 1 0 audiophase def                % the time the sound has been heard, in all
  /life tnlife def
  /lnow tnq { 0 } { /audio.level signal tnenergy 0.4 mul tnup mul } ifelse def
  % On each beat every ring flashes, as loud as the beat (#530): the
  % tunnel's strongest change is on the kick, not when the beat's ring
  % comes near a quarter of a second later.
  /tnkick tnq { 0 } {
    0.15 beatpulse dup 0 gt { 0.8 mul tnup mul 0 audiobeattime tnbloud mul } if
  } ifelse def
  % The beats' rings, as [travel old]: the travel at each of the last
  % beats, newest first, until one is past the nearest drawn (or there are
  % no more). The travel does not run in a quiet, so a ring from before
  % one flies on from where it stood when the music comes back: a beat
  % that the time heard since (the running clock of `1 0 audiophase`,
  % which stops with the quiet) falls short of the time gone since is from
  % before a quiet (old), and so are the older ones. The panel keeps an
  % old beat's ring, unlit, as it held it through the quiet, so the return
  % swaps no ring for a grid ring (#432); the menu bar leaves them out.
  /tnold false def
  /bph [
    0 1 63 {
      audiobeattime dup -1.0e5 lt { pop exit } if
      /tnbt exch def
      tnold not {
        tnt tnbt sub  hrun /audio.level 1 0 tnbt audiophaseat sub sub 0.05 gt {
          compact 1 eq { exit } if
          /tnold true def
        } if
      } if
      /audio.level tnbase tnk tnbt windphaseat
      dup ph life sub lt { pop exit } if
      tnold tnbt tnbloud 3 array astore
    } for
  ] def
  % Every ring as [depth lit], the beats' and the grid's (a grid ring near
  % a beat's is the same ring), then the nearest first, and in the menu bar
  % no more than three. A beat's ring is lit as loud as its beat, and its
  % light fades to a quarter as it comes near (#530), so it does not
  % outshine the beat that launched it.
  /rs [
    bph { aload pop /bld exch def { 0 } { 1 tnu sub tnup mul bld mul } ifelse /bl exch def
      ph exch sub /bd exch def
      tnfar bd tnspeed mul sub  bl 1 bd life div 0.4 mul sub mul  2 array astore } forall
    % the grid: in the panel it runs back past the start, so the tunnel is
    % full from the first sound (#432); the menu bar's builds from it
    ph tnevery div floor cvi -1 ph life sub tnevery div ceiling cvi compact 1 eq { 0 max } if {
      tnevery mul /gp exch def
      false bph { 0 get gp sub abs tnevery 2 div lt or } forall not {
        tnfar ph gp sub tnspeed mul sub lnow 2 array astore
      } if
    } for
  ] def
  % insertion sort by depth, nearest first
  1 1 rs length 1 sub {
    /si exch def /sv rs si get def
    {
      si 0 eq { exit } if
      rs si 1 sub get 0 get sv 0 get gt
        { rs si rs si 1 sub get put /si si 1 sub def } { exit } ifelse
    } loop
    rs si sv put
  } for
  /tndrawn 0 def /tnprevr 1.0e9 def
  /tnalpha tnfade def                   % the menu bar's rings go out too (#351)
  rs {
    compact 1 eq tndrawn 3 ge and { pop exit } if
    aload pop /lit exch def
    dup 0.05 gt { lit 0.2 ph mul 0.3 ph mul ring } { pop } ifelse
  } forall
  /tnalpha 1 def
} def

/scene {
  % the menu bar at 1x: a unit is a device pixel (#584)
  /tnfine compact 1 eq  1 0 dtransform dup mul exch dup mul add sqrt 1.5 lt  and def
  /tnup 1 def           % tnmoving's rise, 1 where it is not drawn
  /live /audio.level hassignal def
  % The panel's quiet (#384): tnq while audioquiet, tnt the time the moving
  % picture is drawn at (the moment audioquiet turned true, once it has),
  % tnu how far the quiet hold has gone (0 while the sound plays, 1 once
  % quiet). The menu bar keeps tnt now and tnu 0.
  /tnq false def /tnt { now } def /tnu 0 def
  compact 0 eq live and {
    /tnq audioquiet def
    tnq { /tnt quietsince /QuietFor audiorule add def /tnu 1 def }
        { /tnu now quietsince sub /QuietFor audiorule div 0 max 1 min def } ifelse
  } if
  /tnsides0 tnsides 16 audiopattern 4 mod get def
  % the menu bar is at rest with no feed, in silence, or while every level
  % is below the gate (the panel: see below)
  /tnheld live { /audio.level 15 0.1 heldsignal } { 0 } ifelse def
  % In the menu bar, while the sound plays, the rest rings fade in as the
  % sound falls quiet, over the quiet hold (from quietsince), under the
  % moving ones, which go out as the level dies: so neither the level
  % reaching the gate nor audioquiet turning true jumps the picture (#351).
  % The panel has one set of rings instead (tnmoving): a crossfade there
  % read as a ghost (#351). It rests only with no feed, or before any sound
  % (its grid runs back past the start, so even a short burst leaves a
  % full tunnel to hold).
  % With a /Gate above /QuietLevel, a level between the two keeps its rings
  % drifting, dim, until audioquiet, instead of resting.
  compact 0 eq {
    live  quietsince -1.0e5 gt and { tnmoving } { tnrest } ifelse
  } { live  audioquiet not and {
    tnheld 0 gt { tnmoving } if
    /tnx now quietsince sub /QuietFor audiorule div 0 max 1 min def
    tnx 0 gt {
      /tnfade 0.5 tnx mul def  /tnamp 0.06 def  /tnalpha tnx def  /tndrawn 0 def /tnprevr 1.0e9 def
      tnrestrings
      /tnalpha 1 def
    } if
  } { tnrest } ifelse } ifelse
  compact 0 eq {
    % a light at the far end of the tunnel on each beat
    0.15 beatpulse tnup mul dup 0 gt {
      0.7 0.25 1 sethsbcolor 0.9 mul 0.05 add setalpha
      width 2 div height 2 div 4 0 360 arc fill
    } { pop } ifelse
    live not {
      /Helvetica findfont 11 selectfont 1 setalpha 0.6 setgray
      12 height 16 sub moveto (no audio feed) show
    } if
  } if
} def
