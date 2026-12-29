import type { Point } from '../story/curves';

// Tracings on the colour atlas, back to front. The pivot is also the
// registration point shared by the engine, particles and window cues.
export type Asset = {
  id: string; name: string; parent?: string; pivot: Point; path: string;
  begin: number; end: number; along?: 'right' | 'down'; detail?: boolean;
};
const assets: Asset[] = [];
function cut(id: string, name: string, parent: string | undefined, pivot: Point, path: string,
  begin: number, end: number, along?: Asset['along'], detail = false) {
  assets.push({ id, name, parent, pivot, path, begin, end, along, detail });
}

// Three banks of clouds remain behind the islands when an island moves.
cut('sunset','晚霞',undefined,[309,142],
  'M0 42 L188 2 L282 14 L312 68 L344 55 L402 109 L461 101 L524 136 L545 134 L560 181 L450 183 L392 174 L328 165 L212 131 L127 196 L0 245Z',.065,.41,'right');
cut('cloud_sea','云海',undefined,[420,862],
  'M0 557 L89 603 L256 728 L414 750 L466 834 L575 827 L721 712 L944 802 L1085 854 L1085 941 H0Z',.31,.81,'right');
cut('east_cloud','东侧云带',undefined,[1496,602],
  'M1210 674 L1399 586 L1647 480 H1672 V719 L1336 713 L1250 689Z',.47,.852,'right');

cut('river','星河',undefined,[1090,708],
  'M768 548 Q1066 546 994 629 L936 652 L1084 689 L1264 725 L1462 750 L1672 803 V941 H888 L1320 802 L873 704 Q783 654 933 601 L764 564Z',.47,.97,'down');
cut('boat','帆船','river',[1138,726],
  'M1081 694 L1093 693 L1136 613 L1172 707 H1184 L1170 739 L1101 728Z M1082 735 L1167 748 L1165 853 L1085 852Z',.65,.83,undefined,true);
cut('town','灯城 · 整岛',undefined,[510,492],
  'M42 344 L101 281 L158 231 L261 182 L322 208 L370 221 L426 198 L512 180 L564 237 L678 219 L808 246 L862 303 L885 368 L904 426 L944 470 L902 527 L858 548 L803 569 L740 611 L639 675 L564 776 L563 807 L495 808 L466 704 L404 658 L402 732 L371 730 L349 659 L312 640 L248 604 L185 554 L148 531 L140 583 L97 564 L77 449 L125 401 L51 401Z',.042,.355);
cut('ridge','山脊屋群','town',[362,241],
  'M128 202 L167 180 L222 156 L267 149 L312 169 L375 174 L428 193 L480 171 L513 159 L571 176 L559 230 L511 249 L406 263 L269 289 L145 256Z',.265,.421);
cut('shop','山顶的家','town',[686,251],
  'M540 155 L556 129 L593 116 L602 108 L602 52 L679 46 L681 106 L748 99 L748 80 L769 81 L770 106 L807 142 L786 156 L785 163 L824 165 L868 224 L829 254 L758 249 L654 253 L561 242 L562 166Z',.42,.585,undefined,true);
cut('dome_isle','天文台 · 整岛',undefined,[1182,142],
  'M1077 149 L1136 113 L1167 124 L1212 126 L1230 119 L1274 138 L1213 158 L1180 181 L1137 160Z',.447,.539);
cut('dome','观星圆顶','dome_isle',[1185,135],
  'M1138 134 L1140 114 L1156 112 L1168 86 L1184 74 L1204 85 L1209 112 L1228 116 L1226 133Z',.512,.638,undefined,true);
cut('grove','花园 · 整岛',undefined,[1374,353],
  'M1171 336 L1202 310 L1251 303 L1329 324 L1459 312 L1545 304 L1585 333 L1560 387 L1528 409 L1506 478 L1484 477 L1461 402 L1430 418 L1364 492 L1283 447 L1259 395 L1206 402Z',.531,.729);
cut('oak','金叶古树','grove',[1485,336],
  'M1458 339 L1464 301 L1420 293 L1379 246 L1424 190 L1485 162 L1524 181 L1547 218 L1578 220 L1611 269 L1575 295 L1513 291 L1504 335Z',.716,.946,undefined,true);
cut('arches','拱门遗迹','grove',[1379,347],
  'M1311 348 L1306 281 H1342 L1341 239 H1367 L1369 273 L1453 274 L1457 341 L1429 340 V314 Q1418 270 1406 311 V344 H1391 V310 Q1376 276 1364 310 V347 H1352 V311 Q1342 283 1331 309 L1325 347Z',.676,.828,undefined,true);
cut('sapling','溪畔小树','grove',[1287,334],
  'M1270 338 L1270 312 L1220 288 L1225 261 L1279 230 L1312 242 L1341 284 L1307 312 L1299 337Z',.646,.777);
cut('falls','瀑布','grove',[1433,354],
  'M1384 348 L1462 350 L1467 471 L1455 545 L1416 545 L1416 373Z',.726,.926,'down',true);

// Each terrace has an independent row of houses and a separate gate.
function home(id: string, name: string, x: number, y: number, w: number, h: number) {
  const start = .132 + (527 - y) * .00051 + x * .0001;
  cut(id,name,'town',[x+w/2,y+h],
    `M${x} ${y+6} l${w*.4} -6 h${w*.6} v${h-3} l${-w*.6} 3 H${x}Z`, start, start + .092, undefined, true);
}
home('summit','岭上白屋',266,181,52,43);
home('summit_east','岭东塔楼',330,192,53,48);
home('west_stairs','西阶一号',58,304,46,31);
home('west_roof','西阶二号',105,295,42,38);
home('west_house','西阶三号',111,264,55,36);
home('west_attic','西阶四号',154,234,48,34);
home('west_bell','钟楼',193,216,40,45);
home('west_inn','西门旅馆',200,257,51,39);
home('inn_roof','旅馆阁楼',241,215,39,41);
home('west_balcony','阳台小楼',250,253,45,39);
home('upstairs','坡上小屋',302,230,37,39);
home('terrace_a','石阶一号',304,291,46,40);
home('terrace_b','石阶二号',343,271,39,52);
home('terrace_c','石阶三号',382,270,43,47);
home('terrace_d','石阶四号',408,242,50,49);
home('terrace_e','石阶五号',454,214,58,52);
home('lane_a','灯街一号',537,256,64,46);
home('lane_b','灯街二号',558,235,62,32);
home('lane_c','灯街三号',601,258,53,42);
home('lane_d','灯街四号',666,245,43,40);
home('lane_e','灯街五号',741,245,72,44);
home('market_a','市集一号',645,304,81,52);
home('market_b','市集二号',715,281,40,40);
home('market_c','市集三号',746,313,50,46);
home('market_d','市集四号',789,286,42,39);
home('market_e','市集五号',797,312,56,41);
home('arcade_a','长廊一号',439,316,49,49);
home('arcade_b','长廊二号',488,324,69,45);
home('arcade_c','长廊三号',419,350,63,50);
home('arcade_d','长廊四号',497,366,97,58);
home('arcade_e','长廊五号',551,411,59,43);
home('arcade_f','长廊六号',609,402,37,45);
home('terrace_f','石阶六号',339,336,67,54);
home('port_a','岸边一号',491,484,67,64);
home('port_b','岸边二号',550,485,39,53);
home('port_c','岸边三号',553,517,73,40);
home('port_d','岸边四号',571,545,82,47);
home('port_e','岸边五号',651,539,79,46);
home('port_f','岸边六号',691,470,68,47);
home('port_g','岸边七号',839,434,64,44);
cut('gate','西城门','town',[237,384],'M179 381 L181 302 L210 292 L298 294 L291 383Z',.19,.329);
cut('station','双拱车站','town',[338,515],'M146 377 L232 376 L293 369 L341 378 L341 426 L418 426 L420 505 L318 542 L258 484 L199 452 L145 424Z',.159,.299);
cut('track','环岛铁路','town',[602,483],
  'M284 548 L393 490 Q689 434 905 389 Q1096 344 848 298 L842 282 Q1034 303 1026 360 L1008 397 L1001 447 L989 447 L982 407 L971 413 L972 462 L957 462 L954 417 L916 441 L824 473 L729 483 L683 498 L676 542 L663 542 L663 485 L631 494 L630 514 L610 514 L609 499 L574 507 L512 507 L436 520 L348 566Z',.262,.536,'right');
cut('train','夜班列车','track',[811,418],
  'M711 429 L715 400 L723 392 L737 387 L887 364 L906 369 L906 395 L883 401 L761 432 L753 440 L712 440Z M708 442 L764 435 L760 450 L708 461Z',.403,.51,'right',true);
export const catalog = assets;
export const byId = new Map(catalog.map(item => [item.id, item]));
