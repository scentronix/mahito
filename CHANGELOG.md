# Changelog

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
