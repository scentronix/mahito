# Changelog

## [0.1.5](https://github.com/scentronix/mahito/compare/v0.1.4...v0.1.5) (2027-01-01)


### Features

* `ma interference` lists a screw in its own thread under `threads` and not as an overlap ([468eff2](https://github.com/scentronix/mahito/commit/468eff2f55d3e7ede5bebca7e7632d98da984751))
* a mirror can join a body to its image ([5edae53](https://github.com/scentronix/mahito/commit/5edae53ff5e2819dd56eb22a968e05a054252e38))
* a sketch on the flat end of a body with spline sides has its splines ([3e6e749](https://github.com/scentronix/mahito/commit/3e6e749828fa51bd87c0618033f027fc9009c8be))
* construction planes at an angle, tangent, halfway or through points, and construction axes and points ([b4aaae6](https://github.com/scentronix/mahito/commit/b4aaae6c0029df76c47c9e6524c484095d1363ed))
* draw an SVG file into a sketch with importSVG ([718f91b](https://github.com/scentronix/mahito/commit/718f91b699440c871b1c7bf076cb6a955930f94c))
* draw sketches on the faces of base flanges, walls, bends and hems ([c1cf03a](https://github.com/scentronix/mahito/commit/c1cf03ad09abdf841ead7704c32e502da5bf9261))
* draw, push and pull ellipses and splines in sketches, though no bodies can be made of them yet ([06241b3](https://github.com/scentronix/mahito/commit/06241b321b1a273d3e3821b0596ee967c9d7ab14))
* export a flat face or a sketch as DXF, for cutting ([955bd25](https://github.com/scentronix/mahito/commit/955bd2596f7fedc58862a48d0df85f81d673616c))
* export the flat pattern of sheet metal, with its bend lines ([0ac4adf](https://github.com/scentronix/mahito/commit/0ac4adfc7e0cfc0420d9dc9a92af255614e40fc1))
* extrude and revolve profiles with ellipses and splines ([58d6aad](https://github.com/scentronix/mahito/commit/58d6aad63e8dea3c582a28eb78f1a32fa4d9384e))
* joints go on corners, construction points and the origin of a part ([5712dd1](https://github.com/scentronix/mahito/commit/5712dd1b85cf4eb353847c17816dfa82e6c46ae4))
* keep materials in push and pull, and compare densities in verify ([fbb7ef7](https://github.com/scentronix/mahito/commit/fbb7ef78453b3208c5d73f87538700923cd8a268))
* loft through profiles, faces and points ([ca039e2](https://github.com/scentronix/mahito/commit/ca039e244f2967b6bb1ec4f090f7998fbfbb660d))
* make bodies of a material, so that their mass is right ([8774f0c](https://github.com/scentronix/mahito/commit/8774f0c18b6cfddc9b2b58f223ad38adf06cf4d9))
* make sheet metal parts with rules, base, edge and contour flanges, and hems ([460cd18](https://github.com/scentronix/mahito/commit/460cd187b0bab42fcbae8c86fa75279a33ac81c9))
* patterns along a path ([097204b](https://github.com/scentronix/mahito/commit/097204bdb9cb390a4d8d850ca3258f46fc086c66))
* patterns and mirrors repeat fillets, chamfers, shells and combines ([ac36540](https://github.com/scentronix/mahito/commit/ac365406645f52f68849986b8084dd922a21f4f1))
* patterns in rows and circles leave copies out, and rows go to both sides ([a21a7ca](https://github.com/scentronix/mahito/commit/a21a7ca4d743a56c3965865590f22203213de1d1))
* patterns of components ([93214e2](https://github.com/scentronix/mahito/commit/93214e2ab76e520a5286c19277758b39bfa88398))
* read sheet metal back from Fusion with ma pull ([cd4855b](https://github.com/scentronix/mahito/commit/cd4855b9352d7f25ee26b964bd2d11cbff63cdb4))
* read the degree, knots and control points of a free-form edge ([bcac8b6](https://github.com/scentronix/mahito/commit/bcac8b6465e05a14fc7c4d9d4f130f8bec1121eb))
* rebuild sheet metal in Fusion with ma push --sheet-metal ([71f2109](https://github.com/scentronix/mahito/commit/71f2109179fa13d8dd59ec7b6bd7e9615eaed457))
* show materials and masses in inspect, measure and diff ([852cf63](https://github.com/scentronix/mahito/commit/852cf63311fee751be53751a0fa9c11b5e53737e))
* unfold sheet metal, cut it while it is flat, and refold it ([82283f3](https://github.com/scentronix/mahito/commit/82283f304f771ea48779d21c23716f5023358008))


### Bug Fixes

* a circular pattern about a tapered or mirrored round face turns the way it does in Fusion ([738590c](https://github.com/scentronix/mahito/commit/738590cf0a4b7a4f0b842007ad6c24538c427646))
* a corner of a part in an assembly can still be used after the part has changed ([f796a17](https://github.com/scentronix/mahito/commit/f796a17b9d62abf85ad7b2f1d79fdae11609f34c))
* a joint on a flat face with an arc round it, or on one that slants, sits where Fusion has it ([ecdb8d9](https://github.com/scentronix/mahito/commit/ecdb8d986096dcb2e7f0c84561d6e47de67f94d6))
* a joint on a round edge of a mirrored extrusion looks the way it does in Fusion, also in existing documents ([22c33cb](https://github.com/scentronix/mahito/commit/22c33cb7ecec4cf467cdeb1b8667c99e9e8cd907))
* a point held on an ellipse or a spline keeps its exact place when its sketch is solved again ([12cbcd8](https://github.com/scentronix/mahito/commit/12cbcd87527a50c8864b1813d05da65056f831cb))
* a point put on a circle from its centre goes to the circle and no longer shrinks it to nothing ([83b3e76](https://github.com/scentronix/mahito/commit/83b3e764c51bbc5997b25a66209cb6c91c637bc4))
* a rectangular pattern goes the way it goes in Fusion ([7442cdc](https://github.com/scentronix/mahito/commit/7442cdcda943773fb4ba93046cc1f7a3d4fe26ad))
* a revolve about a round edge is refused, as in Fusion ([bd4b24f](https://github.com/scentronix/mahito/commit/bd4b24fe0223ca436e43a3c045cd13236327a8e3))
* a sketch on a face also has the ellipses in its outline, as left by a hole at a slant ([91e3c31](https://github.com/scentronix/mahito/commit/91e3c3142b5cffd07b1ae7e73707b0d73ffcf11f))
* a sketch on a face has a circle where a slanted cut that left an ellipse was made level, and the reverse ([1828539](https://github.com/scentronix/mahito/commit/18285399e523490f07f7d7b782148d790401804d))
* arcs of one circle and lines in one line make one face, as in Fusion ([93c3c48](https://github.com/scentronix/mahito/commit/93c3c48a09dd28eab7aa47cf81354e8f3537b556))
* driving a joint in a chain that nothing grounds moves the same parts as in Fusion ([5e5477a](https://github.com/scentronix/mahito/commit/5e5477a56c7879f28719177dd8a5d267c896cc5f))
* fillet the edge of a flat on a bar ([4ddbb0c](https://github.com/scentronix/mahito/commit/4ddbb0c68b1bce35d440cdee5f4ffc73d64a4b36))
* joints and patterns on edges of an older document stay in place when it is pushed ([89829a5](https://github.com/scentronix/mahito/commit/89829a583d14e3ad21490e82e0574821cd13709f))
* joints and patterns on the edges of new features go the same way as in Fusion ([d2303dd](https://github.com/scentronix/mahito/commit/d2303dd530ffc00a9748ab85cc9c6cc4f991a936))
* keep joints where they were driven to when a push makes a sweep after them ([b17ef2d](https://github.com/scentronix/mahito/commit/b17ef2d27be499b98ec055b41fdec2dca0bee296))
* keep the way an edge runs where two bodies are joined end to end ([c5d2c68](https://github.com/scentronix/mahito/commit/c5d2c68fea9f9e11fd3b2e9ea17d931153687355))
* number and name the dimensions of mirrors and patterns as Fusion does ([edbdf68](https://github.com/scentronix/mahito/commit/edbdf68b3ac369a3dac01dc240c464e4cdbf649d))
* number the dimensions after an offset plane as Fusion does ([d12a7af](https://github.com/scentronix/mahito/commit/d12a7af8a4cddc48b4d4491a171b2210b1d0417a))
* points of a sketch on a plane across a curve keep their exact numbers ([13f9af7](https://github.com/scentronix/mahito/commit/13f9af7c8de92aa65c07e4216f767599b7b75b49))
* pull a design in full when a group in its timeline is closed ([36d5e3d](https://github.com/scentronix/mahito/commit/36d5e3d0908d05920e147697a5614cd3a617e5e1))
* push cuts in components that are not at the origin or stand in an older one ([6e8c1a4](https://github.com/scentronix/mahito/commit/6e8c1a45d5ff69aaa28da05eeed970199eb0c37c))
* say which suppressed feature a push cannot make, before it opens a design ([78e9f8c](https://github.com/scentronix/mahito/commit/78e9f8cda5305f938d138965784e02d13a28af2b))
* sketches on faces have the axes and the origin Fusion gives them ([8bd830a](https://github.com/scentronix/mahito/commit/8bd830a769d9033041b52b7f654ca18381647061))
* the axis of a chamfer round an end of a rod or a hole points the way it does in Fusion ([03376f3](https://github.com/scentronix/mahito/commit/03376f31bcd2e2da28a5a95dee1e4488b56584c4))
* the bounding box of a turned ball or ring is no longer slightly too small ([dfdd052](https://github.com/scentronix/mahito/commit/dfdd0521d367a6185d976491478c0960f04341f5))
* the edges at the start of a new partial revolve run the way they do in Fusion ([a3d3167](https://github.com/scentronix/mahito/commit/a3d3167ba94a46c4f5dcd99232c0b2b315411c1b))
* the lines of a sketch on a face run round it the way they do in Fusion ([a9a536a](https://github.com/scentronix/mahito/commit/a9a536a2d7410441bff8a4ebb71ca0dc0972a4ea))
* what is built over an edge that a sketch cannot show is refused, instead of made without it ([835c9fd](https://github.com/scentronix/mahito/commit/835c9fd3487e76ed8797bfb2ad34b2a32255d4d2))
* write the free-form edges of STEP files closer to their faces ([c828c37](https://github.com/scentronix/mahito/commit/c828c372bf3b5cb7e164dcfd16def19909b93988))


### Performance Improvements

* `ma interference` works out what is in a component once, and not again for every copy ([e05361d](https://github.com/scentronix/mahito/commit/e05361d2e22da308181e9c529c1ba853d15fd453))
* find the profiles of a sketch with many splines sooner ([aeae72a](https://github.com/scentronix/mahito/commit/aeae72a6ce1000cc73a1138b73cdaa8f917f8701))
* work out a design with lofts or other free-form shapes in half the time ([afe6f69](https://github.com/scentronix/mahito/commit/afe6f6956a72c80a7df3ca49e96b7d278d2997b7))

## [0.1.4](https://github.com/scentronix/mahito/compare/v0.1.3...v0.1.4) (2026-12-31)


### Features

* keep the threads of holes and shafts ([83458c4](https://github.com/scentronix/mahito/commit/83458c4a14b71218807f07eb57205fc55e6af1ba))
* scripts can set `initialTransform`, where a part was put ([6de5b75](https://github.com/scentronix/mahito/commit/6de5b75988acf92c799029f89884f6a567b34e34))
* show threads in inspect and compare them in verify ([7700e5d](https://github.com/scentronix/mahito/commit/7700e5d285aa5cafe1e658e96a0c179266b5443b))


### Bug Fixes

* `ma push` leaves a copy in the origin where it is ([157a8bb](https://github.com/scentronix/mahito/commit/157a8bb50eca6d41dc86f7f81233942e4a4e9677))
* a component added after `ma pull` no longer takes the place of an existing one ([d39e5e0](https://github.com/scentronix/mahito/commit/d39e5e05ef71c1eb4f4b0da310b7e7a12c6a3037))
* a cut that gets deeper keeps to the bodies it was made on, as in Fusion ([634e68a](https://github.com/scentronix/mahito/commit/634e68a3248d4be6bcc0ef64395d1c602fe51600))
* a pattern or mirror no longer cuts bodies added after the original, as in Fusion ([06ea26d](https://github.com/scentronix/mahito/commit/06ea26dac7505f6a097ce1a77ace1eee378961fc))
* add a joint whose parts are both held, with a warning as Fusion does, also in existing documents ([bc22c76](https://github.com/scentronix/mahito/commit/bc22c760c7768c25c26166f5ce626ec5c4760b6b))
* cut and join parts that were refused, far from the origin or where corners nearly meet ([25d9cc9](https://github.com/scentronix/mahito/commit/25d9cc908cc8001e1be8c10978d47ecccf97fbfb))
* ground new and copied parts as Fusion does ([c4af457](https://github.com/scentronix/mahito/commit/c4af4573594fa4e79429ab38dd45859383705878))
* join two bodies whose faces nearly meet instead of leaving them apart ([052e327](https://github.com/scentronix/mahito/commit/052e327ed08280dd0002eb6665a2cc4f17088431))
* keep copies in a turned component where they are in `ma push` ([9f088cc](https://github.com/scentronix/mahito/commit/9f088ccfc0f0585a14ee72987ac12545f052baac))
* keep parts pinned in `ma pull` ([bcdff91](https://github.com/scentronix/mahito/commit/bcdff917094f42e17203a9d8661532bc2a4d6a67))
* keep which bodies a hole goes through in `ma push` and `ma pull` ([90d0bc4](https://github.com/scentronix/mahito/commit/90d0bc4781c8329abefd0ca88d09eb771f95c9a9))
* let `ma pull` say which bodies lose their material ([20e8c2f](https://github.com/scentronix/mahito/commit/20e8c2f7f0ab751d93581c6b4dc8985abb7bf8ec))
* let `ma pull` say which joints lose their limits ([adcb392](https://github.com/scentronix/mahito/commit/adcb392f72a994026e6ddc972e658e9e0e1ec0cc))
* let `ma push` say that it leaves out where a part was before it was moved ([c39bcc8](https://github.com/scentronix/mahito/commit/c39bcc803ea8737b3b056f087e6a5be5ff022322))
* let a part follow its joint when it is pinned after it, also in existing documents ([cb6b1ad](https://github.com/scentronix/mahito/commit/cb6b1ad62e80ac2d61b39e2659c520d672130da9))
* make boundingBox fit slanted and free-form edges ([ede185a](https://github.com/scentronix/mahito/commit/ede185acfc8fecbe6c86f359d3649553ce5fd56f))
* number the dimensions of a countersunk hole as Fusion does ([c6e2f0f](https://github.com/scentronix/mahito/commit/c6e2f0fbc53c628e05112fb0d895f5514eac4eb6))
* put a copy in a turned component where Fusion does ([c2c8d84](https://github.com/scentronix/mahito/commit/c2c8d84505dce662afac1865a1d93691a342500b))
* put a copy without a place where the first one is, as Fusion does ([d4eb30f](https://github.com/scentronix/mahito/commit/d4eb30fcb8a813606eaea058ef1b1b0d1e0b63a6))
* refuse to add a joint whose first part is pinned, as Fusion does ([287a52a](https://github.com/scentronix/mahito/commit/287a52a1f1d3742d3db83c5ef201ca952dd10897))
* rename a joint along with its motion when it has no name of its own, as in Fusion ([ad9c3b1](https://github.com/scentronix/mahito/commit/ad9c3b1386a3d04dd4ccde72b4e1d3434daf4d4a))
* report a cut that only touches a body far from the origin ([e917353](https://github.com/scentronix/mahito/commit/e917353db943e03808ed75d87a654ebb59e748e0))
* round the angle a joint is driven to as Fusion does ([64ed9fd](https://github.com/scentronix/mahito/commit/64ed9fd86ca95c75be483335d4de74fa71413cd2))
* shell bodies with a groove, a flat or a cross hole that were refused ([d8f47e5](https://github.com/scentronix/mahito/commit/d8f47e5758e65938dd5d94ddbc7e1a6a64685140))
* stop an STL or 3MF export when a feature fails at its refinement ([8bb8a69](https://github.com/scentronix/mahito/commit/8bb8a691e1c11fa0348e0daaf3b2b97bae5950a3))
* turn parts as Fusion does in joints on a slanted face, also in existing documents ([60c891c](https://github.com/scentronix/mahito/commit/60c891cd2c5b83c216d20a3ea2baa1be3340d804))
* turn the offset of a joint along with its motion, also in existing documents ([42d694c](https://github.com/scentronix/mahito/commit/42d694caa65a6c865d93200c1e0f20e44fa7dbf3))
* write STL and 3MF files without folded or doubled triangles ([95576f3](https://github.com/scentronix/mahito/commit/95576f3c17f15866d458aa7b10adaf86cf181041))


### Performance Improvements

* commands no longer work out a design again that has not changed ([055e773](https://github.com/scentronix/mahito/commit/055e773b0537f749faf07f0bc10a313e6d4fcf13))
* finish scripts faster on designs with many parameters ([b7565a4](https://github.com/scentronix/mahito/commit/b7565a44642fee90b85f049f639ea14ca57c7157))
* hundreds of holes in one feature take about half the time ([9ab6cc0](https://github.com/scentronix/mahito/commit/9ab6cc02e7bd4beb8520624ad088c60d54736277))
* remember several designs in the MCP server, not only the last one ([f9d4187](https://github.com/scentronix/mahito/commit/f9d41879b8f7c53498b8dc58215a499a6007ad15))

## [0.1.3](https://github.com/scentronix/mahito/compare/v0.1.2...v0.1.3) (2026-12-30)


### Features

* add ma interference and ma clearance ([909576b](https://github.com/scentronix/mahito/commit/909576bfe106b0f97a174411fb87d7e59a6b040d))
* add sweeps along lines and arcs ([1c1a255](https://github.com/scentronix/mahito/commit/1c1a255499cdfaebe8827e2dcfc691768e488dd0))
* compare two steps with `ma diff` ([efc7e58](https://github.com/scentronix/mahito/commit/efc7e58bd5bb9042d7ecb37ae755c7218e5625d0)), refs [#23](https://github.com/scentronix/mahito/issues/23)
* find a session again after a restart of Fusion ([1b5084d](https://github.com/scentronix/mahito/commit/1b5084d99dcade14f0fa000b2dbab64a7dbf85b9))
* import files of the project folder in scripts ([db46c04](https://github.com/scentronix/mahito/commit/db46c042da8d1d67cb6660c5a47a94209520f686)), refs [#24](https://github.com/scentronix/mahito/issues/24)
* install on linux arm64, from a release or with npm ([ff15980](https://github.com/scentronix/mahito/commit/ff15980c5b5bd15f0efbb378b9b226d2f42defc0))
* measure clearance and find overlapping parts in a script ([b2b34c5](https://github.com/scentronix/mahito/commit/b2b34c59574bb6bca8cc2e8d238ef63621716913))
* put the skill in the release archives and the npm package as SKILL.md ([bc7f926](https://github.com/scentronix/mahito/commit/bc7f9263824d34e1a6fc4a1288786bdb1471ab2c))
* ship a skill for agents, which `ma guide skill` prints ([55b8db0](https://github.com/scentronix/mahito/commit/55b8db0ad11e652714ef3d4d2a2c421b9ee441f9))
* show four sides and a scale in one picture ([de13886](https://github.com/scentronix/mahito/commit/de13886b0b066bc4b5b4d23eb69be78e66a3b1ea))
* show one component or body alone in a picture ([5fa77c4](https://github.com/scentronix/mahito/commit/5fa77c45281726afccd82b84ef4dd5e0f893cd55)), refs [#22](https://github.com/scentronix/mahito/issues/22)
* show the toolpaths of a setup or an operation in a picture ([dd6db98](https://github.com/scentronix/mahito/commit/dd6db9804b8f55b5c05c371844840ab55bf7ea20)), refs [#16](https://github.com/scentronix/mahito/issues/16)


### Bug Fixes

* call an edge an arc or an ellipse only if it is one ([31b544e](https://github.com/scentronix/mahito/commit/31b544e988a264efb93a680b6a41c574972ee60c))
* compare every face in push, pull and verify ([4d6aa1b](https://github.com/scentronix/mahito/commit/4d6aa1b0b060b9a56505542bcdbb56f98d9f3373))
* draw large pictures in a fraction of the memory ([fac778d](https://github.com/scentronix/mahito/commit/fac778db6f9b73f92b8ee8464fda3c45063da682)), refs [#11](https://github.com/scentronix/mahito/issues/11)
* keep every hole open in STL and 3MF files and in pictures ([11ba267](https://github.com/scentronix/mahito/commit/11ba2671dc425845e3075555991f9b790be57d2a))
* keep features on a profile whole when another line divides it ([ef0a615](https://github.com/scentronix/mahito/commit/ef0a615324922e2b4bf126bab85f761bc60047eb))
* keep holes open in meshes where they touch each other or the outline ([25a9fd1](https://github.com/scentronix/mahito/commit/25a9fd1998543b97eeea6aa3d003c05524370fef))
* leave no gaps in STL files beside very thin triangles ([5693108](https://github.com/scentronix/mahito/commit/56931088306f6880f0001c55b47820a2bfb891ee))
* let verify take the middle Fusion gives a groove round a bend ([15ee5b1](https://github.com/scentronix/mahito/commit/15ee5b108238bd2f058c1e3f698c05788feb90e9))
* measure bodies in Fusion at its highest accuracy ([0d94286](https://github.com/scentronix/mahito/commit/0d94286fd23e5a4e11c6276d231447c61b5c7e5c))
* name the features that failed in export, measure, preview, undo and redo ([68f3172](https://github.com/scentronix/mahito/commit/68f3172ee96ed4fa83702a4d282e4d4ffe6279ef))
* number names that are taken, as Fusion does ([9bf7a2f](https://github.com/scentronix/mahito/commit/9bf7a2fd21caadf60c5b00e030e5fde747acf753))
* over MCP, pull another design into a document of its own ([4c760d8](https://github.com/scentronix/mahito/commit/4c760d896bac0c54779e60ae6d459f83468fa945))
* push a pattern of one row as one row ([d98d52e](https://github.com/scentronix/mahito/commit/d98d52e6cfce480bc3141598813af6bec4feebe0))
* refuse a document over MCP that is a link to another kind of file ([22eabcc](https://github.com/scentronix/mahito/commit/22eabcc47f5fe1f590bb4181ac870302f5e1a1e7))
* say why a feature cannot be mirrored or patterned, by its name ([a172f8f](https://github.com/scentronix/mahito/commit/a172f8f4cf234e98e3898220c08f6587989c09ab))
* stop a pull that would replace changes in the document ([1b014bb](https://github.com/scentronix/mahito/commit/1b014bbe8b9b02783d0592cbc9a00743ff2bf545))


### Performance Improvements

* hollow out a part with many holes 14 times faster ([f0b1130](https://github.com/scentronix/mahito/commit/f0b1130da14aa07d4f56d4564b44d35b3069e420))
* weld points without a list for every cell ([993faa4](https://github.com/scentronix/mahito/commit/993faa4d5665f9acc3a735cbbb2896291dd0740c))

## [0.1.2](https://github.com/scentronix/mahito/compare/v0.1.1...v0.1.2) (2026-12-30)


### Features

* install on linux, from a release or with npm ([5ab8095](https://github.com/scentronix/mahito/commit/5ab80953b8e599a11f8f33d891a4b37e8cafb856))


### Bug Fixes

* stop when Chrome fails after it began the social preview ([064740f](https://github.com/scentronix/mahito/commit/064740ff12afa7393d40a63ffa1e2b0cb00d2a4d))
* stop when Chrome takes no picture of the social preview ([300bc99](https://github.com/scentronix/mahito/commit/300bc999bbc5d642ebf3b6583a4b7c5925539e33))
* take a relative path to ma for the social preview ([8893bb5](https://github.com/scentronix/mahito/commit/8893bb5c44c914b00526dc5f0191b6acfd3e5404))
