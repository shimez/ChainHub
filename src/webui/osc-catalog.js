// ChainPad 8227229 web/osc-addresses.js. Code: MIT (below).
// https://docs.vrchat.com/docs/osc-as-input-controller
// VRChat Wiki contributors: https://wiki.vrchat.com/index.php?title=OSC&oldid=71908
// Japanese adaptations, revised for ChainHub: https://creativecommons.org/licenses/by-sa/4.0/
export const license = `MIT License

Copyright (c) 2026 shimez and contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

export const entries = [];
const defaults = {Int32:"0",Float32:"0",Bool:"False",String:""};
function parameter(type,name,description = "",initial = defaults[type],omitted = "") {
  return Object.freeze({type,name,description,initial,omitted});
}
function add(group,signature,address,label,note,example = "") {
  const args = Array.isArray(signature) ? signature : [parameter(signature,"値")];
  entries.push(Object.freeze({group,args:Object.freeze(args),address,label,note:note.trim(),example}));
}
const release = "1 = 押下 / 0 = 解放。1を送信し、操作終了時に別のActionで同じAddressへ0を送信してください。";
const axis = "-1〜1 / 0 = 停止。操作終了時は0へ戻してください。";
const unverified = "ChainPadの実機テストでは動作を確認できていません。";
for (const [name,label,note] of [
  ["Voice","ボイス操作","マイクの動作設定によって変わります。「プッシュトゥトーク」では1でマイクON、0でOFFになります。1を送信し、通話終了時に0を送信してください。"],
  ["Jump","ジャンプ",release+" ワールドがジャンプを許可している場合に動作します。"],
  ["Run","走る",release+" ワールドが走行を許可している場合に動作します。"],
  ["QuickMenuToggleLeft","クイックメニュー（左）",release+" 0→1で切り替えます。"],
  ["QuickMenuToggleRight","クイックメニュー（右）",release+" 0→1で切り替えます。"],
  ["PanicButton","セーフモード","1でセーフモードを有効にします。操作後は0へ戻してください。0ではセーフモードは解除されません。解除はVRChatのUIで行います。"],
  ["ToggleSitStand","座位／立位切り替え","座位／立位を切り替える入力としてWikiに掲載されていますが、"+unverified],
  ["AFKToggle","AFKモード切り替え","1を送信した後、0を送信するとAFK状態が切り替わります。切り替わるのは0を送信した時点です。"]
]) add("基本操作","Int32","/input/"+name,label,note);

for (const [name,label] of [
  ["MoveForward","前進"],["MoveBackward","後退"],["MoveLeft","左へ移動"],["MoveRight","右へ移動"]
]) add("移動・視点","Int32","/input/"+name,label,release);
for (const [side,dir] of [["Left","左"],["Right","右"]]) {
  add("移動・視点","Int32","/input/Look"+side,dir+"を向く",`1で${dir}へ旋回し、0で停止します。VRでは「Comfort Turning（回転のスナップ）」がOFFの場合に動作します。`);
}
for (const [side,dir] of [["Left","左"],["Right","右"]]) {
  add("移動・視点","Int32","/input/Comfort"+side,dir+"へスナップターン",`VRで${dir}へスナップターンします。「Comfort Turning（回転のスナップ）」をONにしてください。1を送信した後、0を送信します。`);
}
for (const [name,label,note] of [
  ["Vertical","前後移動（軸）",axis],["Horizontal","左右移動（軸）",axis],
  ["LookHorizontal","左右視点（軸）","-1〜1で左右の視点を操作します。操作終了時は0へ戻してください。Desktopで動作確認済みです。"],
  ["LookVertical","上下視点（軸）","-1〜1で上下の視点を操作します。操作終了時は0へ戻してください。Desktopで動作確認済みです。WikiではDocs未掲載・OSCQuery掲載と記載。"]
]) add("移動・視点","Float32","/input/"+name,label,note);

for (const [side,hand] of [["Right","右手"],["Left","左手"]]) {
  for (const [name,label] of [["Use","使用"],["Grab","つかむ"],["Drop","離す"]]) {
    add("アイテム","Int32","/input/"+name+side,`${label}（${hand}）`,release+" VR向け入力。");
  }
}
add("アイテム","Float32","/input/MoveHoldFB","保持物を前後移動","保持物を前後に動かす入力として掲載されていますが、"+unverified);
for (const [name,label] of [
  ["SpinHoldCwCcw","保持物を左右回転"],["SpinHoldUD","保持物を上下回転"],["SpinHoldLR","保持物を横方向に回転"],
  ["UseAxisRight","右手の使用（軸）"],["GrabAxisRight","右手のつかみ（軸）"]
]) add("アイテム","Float32","/input/"+name,label,"-1〜1 / 0 = 停止。"+(name.includes("Axis") ? " Docsでは動作未確認、WikiではOSCQuery未掲載と記載。" : ""));

add("カメラ","Int32","/usercamera/Mode","カメラモード","0: OFF / 1: Photo / 2: Stream / 3: Emoji / 4: Multilayer / 5: Print / 6: Drone。");
for (const [name,label,effect] of [
  ["Close","カメラを閉じる","カメラを閉じます"],["Capture","写真を撮る","撮影します"],["CaptureDelayed","タイマー撮影","タイマー撮影を開始します"]
]) add("カメラ","Bool","/usercamera/"+name,label,`true／falseのどちらでも、送信するたびに${effect}。trueを1回だけ送信し、後からfalseを送らないでください。`);

for (const [name,label,note] of [
  ["ShowUIInCamera","UIを写す"],["LocalPlayer","自分を写す"],["RemotePlayer","他プレイヤーを写す"],
  ["Environment","背景を写す"],["GreenScreen","グリーンスクリーン"],
  ["Lock","カメラを固定","カメラ固定の設定です。固定される対象・動作条件は実機で確認中です。"],
  ["SmoothMovement","滑らかな移動"],["LookAtMe","自分を向く"],["AutoLevelRoll","ロール自動水平"],
  ["AutoLevelPitch","ピッチ自動水平"],["Flying","フライング"],
  ["TriggerTakesPhotos","トリガーで撮影","飛行モード中のトリガーによる撮影を、trueで有効、falseで無効にします。"],
  ["DollyPathsStayVisible","Dollyパスを表示","Dolly再生中のパス表示設定として掲載されていますが、"+unverified],
  ["AudioFromCamera","カメラ位置から音声"],["ShowFocus","フォーカス表示"],["Streaming","Spout出力"],
  ["RollWhileFlying","飛行中のロール"],["OrientationIsLandscape","横向き撮影","trueで横向き、falseで縦向きに設定します。"]
]) add("カメラ設定","Bool","/usercamera/"+name,label,note ?? "状態設定：true = 有効 / false = 無効。受信ごとに反転する操作ではありません。");

for (const [name,label,range] of [
  ["Zoom","ズーム","20〜150"],["Exposure","露出","-10〜4"],["FocalDistance","焦点距離","0〜10"],
  ["Aperture","絞り","1.4〜32"],["Hue","グリーンスクリーン色相","0〜360"],["Saturation","グリーンスクリーン彩度","0〜100"],
  ["Lightness","グリーンスクリーン明度","グリーンスクリーンの明度を0〜50で指定します。50を超える値は50に制限されます。"],
  ["LookAtMeXOffset","自分を向く・Xオフセット","-25〜25"],["LookAtMeYOffset","自分を向く・Yオフセット","-25〜25"],
  ["FlySpeed","飛行速度","0〜1で飛行速度を調整します。0で最小速度0.1、1で最大速度15.0。中間値は非線形に変換されるため、送信値と表示速度は一致しません。"],
  ["TurnSpeed","旋回速度","0.1〜5"],["SmoothingStrength","平滑化の強さ","0.1〜10"],
  ["PhotoRate","Dolly撮影レート","0.1〜2"],["Duration","Dollyの長さ","0.1〜60"]
]) add("カメラ調整","Float32","/usercamera/"+name,label,range.endsWith("。") ? range : `Wiki記載範囲：${range}。`);

add("Dolly","Bool","/dolly/Play","Dolly再生／停止","true = 再生 / false = 停止。遅延再生のスキップ・キャンセルにも使用。");
add("Dolly","Float32","/dolly/PlayDelayed","Dolly遅延再生","再生開始までの遅延を秒で指定します。");
for (const [name,label] of [
  ["Import","Dollyパスを読み込む"],["Export","Dollyパスを書き出す"],["ExportLocal","Dollyパスをローカル座標で書き出す"]
]) add("Dolly","String","/dolly/"+name,label,"VRChat側のJSONファイルパスを指定。詳細なパス規則はDolly仕様で確認してください。");
add("アバター","Float32","/avatar/eyeheight","アバターの目の高さ","単位m。公式サポート範囲0.1〜100。ワールドでスケール変更が禁止されている場合は無効。");
add("アバター","Int32","/avatar/parameters/VRCEmote","標準エモート","1〜16。標準Animatorで使われる名前ですが、全アバター共通の必須パラメーターではありません。");
add("チャット","Bool","/chatbox/typing","入力中インジケーター","true = 表示 / false = 非表示。");
add("トラッキング","Float32","/tracking/eye/EyesClosedAmount","両目の閉じ具合","0 = 全開 / 1 = 全閉。継続入力がない場合は10秒後に通常のまばたきへ戻ります。");
[
  "UIの可視化","アセットバンドル情報","ビルド・FPS","出力ログ","ユーザー統計","ネットワークグラフ",
  "同期オブジェクト一覧","PhysBone・Contact可視化","同期オブジェクト情報","プレイヤー情報"
].forEach((label,i) => {
  let note = release+" World Debug Views。";
  if ([0,6,8,9].includes(i)) note += "ワールド作者、またはWorld Debuggingが有効なワールドで利用。";
  if (i === 0) note += " WikiではDocs未掲載・OSCQuery掲載と記載。";
  if (i === 7) note = "PhysBone・Contactの可視化。ワールド作者、またはWorld Debuggingが有効なワールドで利用する項目ですが、"+unverified;
  add("デバッグ","Int32","/input/ShowDebugInfo"+i,label,note);
});
// ChainHub additions, 2026-12-14. Wiki OSC oldid=71908 (write-only rows).
// /docs/osc-as-input-controller, /docs/osc-trackers, /docs/osc-eye-tracking
// (2025-11-13) and /docs/vrchat-202612 (single-pulse head position).
add("チャット",[
  parameter("String","本文","UTF-8、最大144文字・折り返しを含め9行まで"),
  parameter("Bool","即時送信","true：すぐ送信 / false：キーボードに下書きを表示"),
  parameter("Bool","通知音","即時送信時のみ。falseで通知音なし","False","true（通知音あり）")
],"/chatbox/input","チャットボックス入力","本文を入力または送信します。初期生成は必須の2個です。","「こんにちは」, true, false");

const float = (name,description,initial) => parameter("Float32",name,description,initial);
const axes = ["X","Y","Z"];
const directions = ["右","上","前"];
const position = axes.map((axis,i) => float(axis,`位置（m）・正方向は${directions[i]}`));
const rotation = axes.map((axis,i) => float(axis,`回転（度）・正方向は${["下向き","右向き","左傾き"][i]}`));
for (const id of [1,2,3,4,5,6,7,8,"head"]) {
  const path = `/tracking/trackers/${id}/`;
  const head = id === "head";
  const name = head ? "頭部" : `トラッカー ${id}`;
  const use = head ? "任意の位置合わせ用。単発送信で即時補正。" : "フルボディIKのキャリブレーションと継続的な追跡データが必要です。";
  add("トラッキング",position,path+"position",name+"の位置",
    use+" Unity左手系のワールド座標。"+(head ? "頭部ボーン基準（目ではありません）。" : ""),"0, 1.2, 0.1");
  add("トラッキング",rotation,path+"rotation",name+"の回転",
    use+" ワールド空間のオイラー角。送信順はX・Y・Z、内部適用順はZ・X・Y。"+(head ? "ヨー補正用。300ms以内の再送は連続入力扱い。" : ""),"0, 15, 0");
}

function eye(name,label,args,note,example) {
  add("トラッキング",args,"/tracking/eye/"+name,label,
    note+" 視線入力は同時に1方式のみ。10秒間未受信で自動視線に戻ります。",example);
}
const angles = (side = "") => [float(side+"Pitch","上下（度）・下が正"),float(side+"Yaw","左右（度）・右が正")];
const vector = (side = "",unit = "正規化成分") => axes.map((axis,i) =>
  float(side+axis,`${unit}・正方向は${directions[i]}`,axis === "Z" ? "1" : "0"));
eye("CenterPitchYaw","中央視線の角度",angles(),"注視距離はレイキャストで決定。","-15.252, 20.128");
eye("CenterPitchYawDist","中央視線の角度と距離",[...angles(),float("距離","注視距離（m）","1")],
  "注視距離を直接指定。","-15.252, 20.128, 0.503");
eye("CenterVec","中央視線の方向",vector(),"HMDローカルの単位ベクトル。注視距離はレイキャストで決定。","0.332, 0.263, 0.905");
eye("CenterVecFull","中央視線の方向と距離",vector("","成分（m）"),
  "HMDローカルのベクトル。長さが注視距離。","0.167, 0.132, 0.456");
eye("LeftRightPitchYaw","左右の視線の角度",[...angles("左眼 "),...angles("右眼 ")],
  "左眼、右眼の順に角度を指定。","-14.903, 23.592, -15.560, 16.503");
eye("LeftRightVec","左右の視線の方向",[...vector("左眼 "),...vector("右眼 ")],
  "HMDローカルの単位ベクトルを左右それぞれ指定。","0.387, 0.257, 0.886, 0.274, 0.268, 0.923");
Object.freeze(entries);
