# Changelog

## [0.3.238](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.237...carrick-v0.3.238) (2026-12-23)


### Features

* **compiler engine:** every test runs the engine bundle (L9 P3) ([#5822](https://github.com/carrick-tools/carrick/issues/5822)) ([45d9a82](https://github.com/carrick-tools/carrick/commit/45d9a82b61e6e713bd6ff83010021da4d0128dfc))
* **compiler engine:** the compiler layer writes a linked workspace package as its declaring file ([#5816](https://github.com/carrick-tools/carrick/issues/5816)) ([2bd1e07](https://github.com/carrick-tools/carrick/commit/2bd1e079cd23df409171780aca7325f1bed1e26c))
* **engine:** ship TypeScript 7 only to customers and tsrs only to the cloud (L9 P4) ([#5827](https://github.com/carrick-tools/carrick/issues/5827)) ([5ef0248](https://github.com/carrick-tools/carrick/commit/5ef0248691508a040a8e2412163473dbc3823121))
* **scan:** an index scan walks carried services whose stored rows another walk wrote (L10 S3) ([#5814](https://github.com/carrick-tools/carrick/issues/5814)) ([3cb1278](https://github.com/carrick-tools/carrick/commit/3cb12789ab0365a6ecbe68974dd692d0013ae5d1))
* **scan:** one "already tried at this build" mark bounds both retries (L10 S3b) ([#5818](https://github.com/carrick-tools/carrick/issues/5818)) ([2556a61](https://github.com/carrick-tools/carrick/commit/2556a61b1baf23fe879015a07eea9e14ecade299))
* **scan:** the index states the component files a scan did not open ([#5824](https://github.com/carrick-tools/carrick/issues/5824), part 1) ([#5833](https://github.com/carrick-tools/carrick/issues/5833)) ([67023ff](https://github.com/carrick-tools/carrick/commit/67023ffef79c218a11db5d0a56628d569e43f816))


### Bug Fixes

* **capture:** a text locator skips member and key names ([#5832](https://github.com/carrick-tools/carrick/issues/5832)) ([9bd4402](https://github.com/carrick-tools/carrick/commit/9bd44029e81d15e9a3345f22439d4dbe8b5a1f9c))
* **compiler engine:** the layer answers which symbol a printed name names where the library lister prints ([#5837](https://github.com/carrick-tools/carrick/issues/5837)) ([2d3dd92](https://github.com/carrick-tools/carrick/commit/2d3dd92e9a73cfedf23da741382723ec8ba405c1))
* **scan:** a call through a client whose base was not read states an unread base ([#5825](https://github.com/carrick-tools/carrick/issues/5825)) ([#5835](https://github.com/carrick-tools/carrick/issues/5835)) ([c2d6f19](https://github.com/carrick-tools/carrick/commit/c2d6f19d0c2440cb6ef4b62104a4689550e94a4c))
* **scanner:** a typed same-file definition no longer holds a service's analysis back ([#5829](https://github.com/carrick-tools/carrick/issues/5829)) ([ab431e9](https://github.com/carrick-tools/carrick/commit/ab431e9242917cad962c9b9cb97a6f605de5eea1))

## [0.3.237](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.236...carrick-v0.3.237) (2026-12-22)


### Features

* **compiler engine:** empty the compiler layer's failing list (L9 P2) ([#5819](https://github.com/carrick-tools/carrick/issues/5819)) ([9dde86c](https://github.com/carrick-tools/carrick/commit/9dde86c29900cd2ce28a5f3b7787e327aa28305b))
* **compiler engine:** one laying function for both compilers, and the walk-version guard on tsrs ([#5813](https://github.com/carrick-tools/carrick/issues/5813)) ([c2e0449](https://github.com/carrick-tools/carrick/commit/c2e0449f103988c29295e0e85bd67afb4d07b37f))
* **compiler engine:** the layer reads the engine's own library files, and no package lays a compiler ([#5820](https://github.com/carrick-tools/carrick/issues/5820)) ([83fe82c](https://github.com/carrick-tools/carrick/commit/83fe82c141763c897f332d13153d975f09e22c5d))
* **npm:** customer packages ship without the tsrs addon ([#5701](https://github.com/carrick-tools/carrick/issues/5701)) ([#5705](https://github.com/carrick-tools/carrick/issues/5705)) ([3b66cda](https://github.com/carrick-tools/carrick/commit/3b66cda53ed63f2fb21bfc2874a0fbb65ae99949))
* **skills:** each audit fix item says its next edit, change, what must stay the same and its check ([#5812](https://github.com/carrick-tools/carrick/issues/5812)) ([4af68f7](https://github.com/carrick-tools/carrick/commit/4af68f768c603d19dcfadef816be9fa4970796f2))


### Bug Fixes

* **compiler engine:** a JavaScript let without an initialiser is typed from its assignments on the layer ([#5804](https://github.com/carrick-tools/carrick/issues/5804)) ([9cb0648](https://github.com/carrick-tools/carrick/commit/9cb064806ce3ff8b4ce9bd748cb51bbd518853c8))
* **compiler engine:** a receiving type that requires a method is built from the body, not judged against it ([#5801](https://github.com/carrick-tools/carrick/issues/5801)) ([#5805](https://github.com/carrick-tools/carrick/issues/5805)) ([7f9ea0c](https://github.com/carrick-tools/carrick/commit/7f9ea0c9799b09d8771eec8d8f6f5ae3ced9ae00))
* **compiler engine:** read a member the compiler copied from its declaration ([#5800](https://github.com/carrick-tools/carrick/issues/5800)) ([#5806](https://github.com/carrick-tools/carrick/issues/5806)) ([73ff6fb](https://github.com/carrick-tools/carrick/commit/73ff6fb428633d236b89fe3cfe67759d91e6f81c))
* **compiler engine:** the layer writes a split file's declaration where its importers name it ([#5808](https://github.com/carrick-tools/carrick/issues/5808)) ([ec83f5f](https://github.com/carrick-tools/carrick/commit/ec83f5ff0137450f827901a3c2d8e7c714f969c0))
* **scanner:** an untyped-key element access reads as an untyped receiver on the layer ([#5815](https://github.com/carrick-tools/carrick/issues/5815)) ([#5817](https://github.com/carrick-tools/carrick/issues/5817)) ([892553a](https://github.com/carrick-tools/carrick/commit/892553af0373de9c5cc34b6a02c98584b59b119e))
* **skills:** the audit sets calls only a model states apart from proved ones, and counts them ([#5809](https://github.com/carrick-tools/carrick/issues/5809)) ([d0e154d](https://github.com/carrick-tools/carrick/commit/d0e154d4359c0023d944d8c45bff5fbbef0084cc))

## [0.3.236](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.235...carrick-v0.3.236) (2026-12-21)


### Features

* **refresh:** refresh downloads the position rows this build can use ([#3245](https://github.com/carrick-tools/carrick/issues/3245)) ([#5790](https://github.com/carrick-tools/carrick/issues/5790)) ([0ed1d6e](https://github.com/carrick-tools/carrick/commit/0ed1d6e015e813addaf9eed981cc2e14b94de430))


### Bug Fixes

* **scanner:** a stopped body ask keeps its row; a PR judges again a pair main lost for a passing reason ([#5788](https://github.com/carrick-tools/carrick/issues/5788)) ([7b49a36](https://github.com/carrick-tools/carrick/commit/7b49a36ed085a07ab6f3cf1915806a6a9d61ba50))


### Documentation

* refresh downloads the cloud's position rows ([#3245](https://github.com/carrick-tools/carrick/issues/3245)) ([#5796](https://github.com/carrick-tools/carrick/issues/5796)) ([96bfaa3](https://github.com/carrick-tools/carrick/commit/96bfaa391ecbf9d0bafbacc5f19ed8a6ae0abe88))

## [0.3.235](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.234...carrick-v0.3.235) (2026-12-21)


### Features

* **compiler engine:** position rows come from the compiler layer (L6) ([#5753](https://github.com/carrick-tools/carrick/issues/5753)) ([74db787](https://github.com/carrick-tools/carrick/commit/74db787c54b1739c341b9de54a42433d4c285905))
* **pair judge:** a stored answer's read span can name a sibling repo ([#5795](https://github.com/carrick-tools/carrick/issues/5795)) ([8a7a5cb](https://github.com/carrick-tools/carrick/commit/8a7a5cbe94b6bf300f9199610a4a01323fb768dc))


### Bug Fixes

* **compiler engine:** the compiler layer reads a Windows file name as one form, and CI runs it on Windows ([#5780](https://github.com/carrick-tools/carrick/issues/5780)) ([0344f64](https://github.com/carrick-tools/carrick/commit/0344f64a8720f3edcd45831c9e2fc202cd152806))
* **scanner:** a compiler stop is shown where it happened and never carried ([#5781](https://github.com/carrick-tools/carrick/issues/5781)) ([b3fddc8](https://github.com/carrick-tools/carrick/commit/b3fddc8f04ce646423a7eccd56acffad37d812b4))
* **scanner:** save sites unread as compiler_stopped when the compiler stops twice ([#5769](https://github.com/carrick-tools/carrick/issues/5769)) ([031ac6f](https://github.com/carrick-tools/carrick/commit/031ac6f92bc9b1d5f56380f8b763d02c99ae2553))


### Performance

* **compiler engine:** read SyntaxKind once and keep printed-text names per process ([#5776](https://github.com/carrick-tools/carrick/issues/5776)) ([6ad6aca](https://github.com/carrick-tools/carrick/commit/6ad6acabe53d6ec367aba3620f75a41f61a03d86))

## [0.3.234](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.233...carrick-v0.3.234) (2026-12-20)


### Features

* **compiler engine:** the TypeScript 7 layer keeps one program through a service's edits ([#5759](https://github.com/carrick-tools/carrick/issues/5759)) ([95ee1c2](https://github.com/carrick-tools/carrick/commit/95ee1c27e403bfbefcdde78ce04df6fb510d63a0))


### Bug Fixes

* **compiler engine:** a type place on a framework response type reads the body type inside it ([#5761](https://github.com/carrick-tools/carrick/issues/5761)) ([61ea5e4](https://github.com/carrick-tools/carrick/commit/61ea5e4a31fe97d7225828c5ca8987a513d29dea))
* **compiler engine:** list a carried service's pair parts when its stored copy is this tree's code ([#5764](https://github.com/carrick-tools/carrick/issues/5764)) ([03bc480](https://github.com/carrick-tools/carrick/commit/03bc480e6b419df5923727c300e77da42e4e6c92))
* **engine:** the type queue asks only sides a place can fill ([#5763](https://github.com/carrick-tools/carrick/issues/5763)) ([8979ad1](https://github.com/carrick-tools/carrick/commit/8979ad11fa66ed290b7ab38e092537eb07613ebd)), closes [#5739](https://github.com/carrick-tools/carrick/issues/5739)

## [0.3.233](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.232...carrick-v0.3.233) (2026-12-20)


### Features

* **compiler engine:** a layer that answers TypeScript's API from TypeScript 7 ([#5748](https://github.com/carrick-tools/carrick/issues/5748)) ([5a3de5e](https://github.com/carrick-tools/carrick/commit/5a3de5e898953b90d78a689c7a7bee2aff40466e))


### Bug Fixes

* **compiler engine:** a signature-tail annotation place counts only the outermost type node ([#5740](https://github.com/carrick-tools/carrick/issues/5740)) ([68f3851](https://github.com/carrick-tools/carrick/commit/68f3851a769bc679b1a34660de4d768a7cc84761))
* **compiler engine:** lift two model type-place refusals (projected member, unresolved import) ([#5742](https://github.com/carrick-tools/carrick/issues/5742)) ([f481b76](https://github.com/carrick-tools/carrick/commit/f481b76cc59c30f23c29636247eaec3b8dca0b17))
* **held:** the package parses through TypeScript 7 and a deleted file is closed ([#5751](https://github.com/carrick-tools/carrick/issues/5751)) ([d0cd3c5](https://github.com/carrick-tools/carrick/commit/d0cd3c5d2df425487aeb8b6ff48cebc49a823716))


### Refactoring

* **compiler engine:** one common-folder function, and TypeScript reads bun's lockfile ([#5754](https://github.com/carrick-tools/carrick/issues/5754)) ([99be3d0](https://github.com/carrick-tools/carrick/commit/99be3d01fbb7f76742d623daf293b892246545d7))

## [0.3.232](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.231...carrick-v0.3.232) (2026-12-20)


### Features

* **compiler engine:** the cloud package's compat judge runs on tsrs 7.1.0 ([#5726](https://github.com/carrick-tools/carrick/issues/5726)) ([8281e8b](https://github.com/carrick-tools/carrick/commit/8281e8b693ba7ff6142878eb0f8a904fa263b928))

## [0.3.231](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.230...carrick-v0.3.231) (2026-12-20)


### Features

* **compiler engine:** the compat judge's type walk runs on TypeScript 7 ([#5717](https://github.com/carrick-tools/carrick/issues/5717)) ([fd88558](https://github.com/carrick-tools/carrick/commit/fd88558e8473626437fb51ff5678f503ce356dbd))


### CI/CD

* **npm:** name the platform packages in the package only when it is packed ([#5116](https://github.com/carrick-tools/carrick/issues/5116)) ([#5716](https://github.com/carrick-tools/carrick/issues/5716)) ([44a9976](https://github.com/carrick-tools/carrick/commit/44a997677b5c2171f15fa1db240b2d954901f8f6))

## [0.3.230](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.229...carrick-v0.3.230) (2026-12-19)


### Features

* **compiler engine:** tsrs answers implementations under the tsrs engine ([#5703](https://github.com/carrick-tools/carrick/issues/5703)) ([9994609](https://github.com/carrick-tools/carrick/commit/99946096bca6a5be12c62420c7969b121f0e98ac))
* **npm:** each release also publishes a package for the cloud runner ([#5701](https://github.com/carrick-tools/carrick/issues/5701)) ([#5704](https://github.com/carrick-tools/carrick/issues/5704)) ([ec6b917](https://github.com/carrick-tools/carrick/commit/ec6b91776d994412ef51b05b6923f94e7976dffe))

## [0.3.229](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.228...carrick-v0.3.229) (2026-12-19)

No code changes since the release before it.

## [0.3.228](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.227...carrick-v0.3.228) (2026-12-19)


### Features

* **pair-judge:** stored pair answer records what it read outside its packet (PR A of [#4737](https://github.com/carrick-tools/carrick/issues/4737)) ([#5702](https://github.com/carrick-tools/carrick/issues/5702)) ([3626dae](https://github.com/carrick-tools/carrick/commit/3626dae97224accfdfe61df80fd560294cec2e6a))


### Bug Fixes

* **scanner:** a call that writes its dispatch case as a literal keeps it ([#5161](https://github.com/carrick-tools/carrick/issues/5161)) ([#5698](https://github.com/carrick-tools/carrick/issues/5698)) ([13aa4a0](https://github.com/carrick-tools/carrick/commit/13aa4a093872f7d8c38d2da3fa0e6a7edc02bf83))

## [0.3.227](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.226...carrick-v0.3.227) (2026-12-19)

No code changes since the release before it.

## [0.3.226](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.225...carrick-v0.3.226) (2026-12-19)

No code changes since the release before it.

## [0.3.225](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.224...carrick-v0.3.225) (2026-12-18)


### Bug Fixes

* **compiler engine:** a request place is a value the call sends, never the call ([#5607](https://github.com/carrick-tools/carrick/issues/5607)) ([e05fb88](https://github.com/carrick-tools/carrick/commit/e05fb88c09643918eada9b8e64a2cea6cd359b54))
* **compiler engine:** read a request apart from a continuation that reshapes it ([#5608](https://github.com/carrick-tools/carrick/issues/5608)) ([bfc5c13](https://github.com/carrick-tools/carrick/commit/bfc5c13e2c9749d6c109bfeb953e743d4facbadc))

## [0.3.224](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.223...carrick-v0.3.224) (2026-12-18)


### Bug Fixes

* **sidecar:** take the tsrs checker inside a region each build frees ([#5448](https://github.com/carrick-tools/carrick/issues/5448)) ([#5689](https://github.com/carrick-tools/carrick/issues/5689)) ([0973046](https://github.com/carrick-tools/carrick/commit/09730469cf46dd468fac38f06dc3b86c8014346a))


### Refactoring

* **cli:** remove the laptop scan (carrick[#5324](https://github.com/carrick-tools/carrick/issues/5324)) ([#5683](https://github.com/carrick-tools/carrick/issues/5683)) ([4574aac](https://github.com/carrick-tools/carrick/commit/4574aac52da13e731b4fe506aed298cf5331c5db))


### Documentation

* **agents:** align AGENTS.md with current release, build and protocol rules ([#5671](https://github.com/carrick-tools/carrick/issues/5671)) ([d8a282f](https://github.com/carrick-tools/carrick/commit/d8a282f7bddf65219b61625d0af3b6602bf36802))

## [0.3.223](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.222...carrick-v0.3.223) (2026-12-18)


### Bug Fixes

* **types:** type and pair a call keyed with a host another repo declares internal ([#5663](https://github.com/carrick-tools/carrick/issues/5663)) ([9356563](https://github.com/carrick-tools/carrick/commit/93565637d849d5336ccfca884e54ca1b35dff3d7))

## [0.3.222](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.221...carrick-v0.3.222) (2026-12-17)


### Features

* **compiler engine:** the pair queue reads a route in a sibling checkout ([#5640](https://github.com/carrick-tools/carrick/issues/5640)) ([0b26b4a](https://github.com/carrick-tools/carrick/commit/0b26b4a85bd7c8c6854a9cbc090c3853a7c9e264))

## [0.3.221](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.220...carrick-v0.3.221) (2026-12-17)


### CI/CD

* **release:** start auto-release after the inherit workflow; hold when the release PR's checks still run ([#5660](https://github.com/carrick-tools/carrick/issues/5660)) ([5fba6e5](https://github.com/carrick-tools/carrick/commit/5fba6e5577d4e47728bc10adf6d3b688471efc07))

## [0.3.220](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.219...carrick-v0.3.220) (2026-12-17)


### Bug Fixes

* **release:** auto-release checks the PR's own diff and moves the release branch ([#5656](https://github.com/carrick-tools/carrick/issues/5656)) ([e6ed370](https://github.com/carrick-tools/carrick/commit/e6ed370a454f66a04c9309e7927dacc13eb0b92c))

## [0.3.219](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.218...carrick-v0.3.219) (2026-12-17)


### Bug Fixes

* **pr:** a removal an unread registration may serve is not marked as the PR's ([#3224](https://github.com/carrick-tools/carrick/issues/3224)) ([#5643](https://github.com/carrick-tools/carrick/issues/5643)) ([ee18e54](https://github.com/carrick-tools/carrick/commit/ee18e54cf8ccbaecd543fc317f92ca5cc5efb810))

## [0.3.218](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.217...carrick-v0.3.218) (2026-12-17)


### Features

* **compiler engine:** apply kept pair-judge answers after the judge (PJ-S2) ([#5625](https://github.com/carrick-tools/carrick/issues/5625)) ([4c521cb](https://github.com/carrick-tools/carrick/commit/4c521cbdd76f34b7f5e3b4d2852f445d9ba3eddd))
* **compiler engine:** the pair queue lists every protocol's other end ([#5638](https://github.com/carrick-tools/carrick/issues/5638)) ([57e9955](https://github.com/carrick-tools/carrick/commit/57e995592a2a351358cec59ba1729935482f62f4))
* **pair judge:** the pair queue and the one packet-span function (PJ-S1) ([#5624](https://github.com/carrick-tools/carrick/issues/5624)) ([73f72d3](https://github.com/carrick-tools/carrick/commit/73f72d38bdd67d19379819a3598254446b4061f1))


### Bug Fixes

* **check:** an unsure stored mismatch no longer dates a proven edit-time break ([#5627](https://github.com/carrick-tools/carrick/issues/5627)) ([#5632](https://github.com/carrick-tools/carrick/issues/5632)) ([701e783](https://github.com/carrick-tools/carrick/commit/701e783089299a075e3680edde3afb2687ce984b))
* **compiler engine:** a model-decided verdict never hides or passes as a proof (PJ-S3) ([#5626](https://github.com/carrick-tools/carrick/issues/5626)) ([27cc773](https://github.com/carrick-tools/carrick/commit/27cc773fe69324e604d97658ed0c74668b4f3d48))
* **compiler engine:** pair-judge reason sentences after the wording pass ([#5636](https://github.com/carrick-tools/carrick/issues/5636)) ([465c8b1](https://github.com/carrick-tools/carrick/commit/465c8b1e115e1406f7ece74f2fa0a3053fe06d93))
* **report:** list model-judged and unproven mismatches apart from contract risks ([#5633](https://github.com/carrick-tools/carrick/issues/5633)) ([8b5c4b9](https://github.com/carrick-tools/carrick/commit/8b5c4b906600d441b620f91a50a07a5d9e4ee496))

## [0.3.217](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.216...carrick-v0.3.217) (2026-12-16)


### Features

* **sidecar:** write the wire queue of typed calling sides to the question-queue file ([#5618](https://github.com/carrick-tools/carrick/issues/5618)) ([30c72bb](https://github.com/carrick-tools/carrick/commit/30c72bbb795887910e19182773820666f810f64c))


### Bug Fixes

* **compiler engine:** type a sibling-package file under the project that imports it ([#5611](https://github.com/carrick-tools/carrick/issues/5611)) ([d095e3e](https://github.com/carrick-tools/carrick/commit/d095e3ef660c04d2b2376a00691afaea40150b9a))

## [0.3.216](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.215...carrick-v0.3.216) (2026-12-16)


### Bug Fixes

* **compiler engine:** a request body written as JSON text is read as the value it holds ([#5603](https://github.com/carrick-tools/carrick/issues/5603)) ([0c23a92](https://github.com/carrick-tools/carrick/commit/0c23a92f89c5b0aaf32688181e1540aff524f463))

## [0.3.215](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.214...carrick-v0.3.215) (2026-12-16)


### Features

* **boundary:** save an unparsed declaration text on the service boundary ([#4226](https://github.com/carrick-tools/carrick/issues/4226)) ([#4650](https://github.com/carrick-tools/carrick/issues/4650)) ([d6a4653](https://github.com/carrick-tools/carrick/commit/d6a46532bff8f90f3ed41bf2411c292e078ad6dd))
* **check:** print possible pairs a model found for the changed files ([#4982](https://github.com/carrick-tools/carrick/issues/4982)) ([48181fb](https://github.com/carrick-tools/carrick/commit/48181fb7e04c5ffbab1caea0f83e191595b348b6))
* **cli:** stop offering the old way to build an index ([#5088](https://github.com/carrick-tools/carrick/issues/5088)) ([261960c](https://github.com/carrick-tools/carrick/commit/261960cd16b3fdf132530005f5924a858e782cab))
* **compiler engine:** a schema-validated request names its schema's declaration ([#2148](https://github.com/carrick-tools/carrick/issues/2148) H3) ([#4417](https://github.com/carrick-tools/carrick/issues/4417)) ([2b3d12a](https://github.com/carrick-tools/carrick/commit/2b3d12ae3b7f840d40c9279fbabf4b5f2411fced))
* **compiler engine:** a tsrs print in TypeScript 6's form (tsrs T4) ([#5437](https://github.com/carrick-tools/carrick/issues/5437)) ([2858eeb](https://github.com/carrick-tools/carrick/commit/2858eeb18b24feafb77366c5b84b8da5c41fb2db))
* **compiler engine:** answer infer on tsrs through a checker facade (tsrs T3) ([#5434](https://github.com/carrick-tools/carrick/issues/5434)) ([05ba94c](https://github.com/carrick-tools/carrick/commit/05ba94c10280dd9d48224ca8f20a6259639afec1))
* **compiler engine:** count the tsrs bridge's calls and re-anchorings, keep a fall-back's response ([#5440](https://github.com/carrick-tools/carrick/issues/5440)) ([73591d9](https://github.com/carrick-tools/carrick/commit/73591d93d37cc94abdd1b698bd4e1f7950df272f))
* **compiler engine:** go-to-definition on tsrs without the language service (T6) ([#5445](https://github.com/carrick-tools/carrick/issues/5445)) ([ec28999](https://github.com/carrick-tools/carrick/commit/ec289993c5126b9d89a04723c80bff91982ee2fa))
* **compiler engine:** judge a procedure call by the consumer's own code in the retype ([#937](https://github.com/carrick-tools/carrick/issues/937) T-A) ([#4578](https://github.com/carrick-tools/carrick/issues/4578)) ([f49ba0c](https://github.com/carrick-tools/carrick/commit/f49ba0cc04a473d78326ad699aa2a570880e0695))
* **compiler engine:** pin and build the tsrs crates in crates/tsrs-bridge ([#5428](https://github.com/carrick-tools/carrick/issues/5428)) ([6212b7c](https://github.com/carrick-tools/carrick/commit/6212b7c44bba65ac2d6694939fed2365db34cb6e))
* **compiler engine:** ship carrick-tsrs.node beside the binary ([#5430](https://github.com/carrick-tools/carrick/issues/5430)) ([34f190e](https://github.com/carrick-tools/carrick/commit/34f190ed4a8497153a49c1915d31d703e1f9274b))
* **compiler engine:** split the prescreen log line into add time, answer time, reached and carried calls ([#5458](https://github.com/carrick-tools/carrick/issues/5458)) ([0be9505](https://github.com/carrick-tools/carrick/commit/0be9505541b3abdb86179799f115f887e84c66bc))
* **compiler engine:** the unwidened pass on the tsrs bridge builds no TypeScript 6 program (tsrs T5) ([#5444](https://github.com/carrick-tools/carrick/issues/5444)) ([4f28fc7](https://github.com/carrick-tools/carrick/commit/4f28fc718110f51797f613252e2ac316fa1444a9))
* **compiler-engine:** log program build time and file count at info (A1 F-time) ([#5365](https://github.com/carrick-tools/carrick/issues/5365)) ([b3faf78](https://github.com/carrick-tools/carrick/commit/b3faf78abe524eae40e23833ead91953cc777748))
* **compiler-engine:** write_shadow action for a held-open compiler ([#4491](https://github.com/carrick-tools/carrick/issues/4491)) ([bc12519](https://github.com/carrick-tools/carrick/commit/bc125191a516322efe3cc1db29c07da697fb3cb6))
* **doctor:** tell why the compiler check holds nothing ([#5133](https://github.com/carrick-tools/carrick/issues/5133) T1) ([#5138](https://github.com/carrick-tools/carrick/issues/5138)) ([705d525](https://github.com/carrick-tools/carrick/commit/705d52531f8a7ca060f3dcd642c666e95fcc0696))
* **editor:** break on save marks the line that caused the break ([#5254](https://github.com/carrick-tools/carrick/issues/5254)) ([2e60bee](https://github.com/carrick-tools/carrick/commit/2e60beea02521a8bc5701d718e9e11ba07f5ec4a))
* **editor:** carrick.findSimilar, an on-demand find similar functions command ([#5274](https://github.com/carrick-tools/carrick/issues/5274)) ([f19171b](https://github.com/carrick-tools/carrick/commit/f19171b51c3e4aca4a4da241f1c01eab3354f287))
* **editor:** the status bar says what the last check covered ([#5256](https://github.com/carrick-tools/carrick/issues/5256)) ([773cad1](https://github.com/carrick-tools/carrick/commit/773cad199b08d57cba19482a6c586a2504d338a4))
* **engine:** a push run says what reusing stored answers would take (log only) ([#5464](https://github.com/carrick-tools/carrick/issues/5464)) ([28e190a](https://github.com/carrick-tools/carrick/commit/28e190a98fb62008fdc74995f861f10212233d9f))
* **engine:** export the judge's GraphQL rules for the held check (S-G1) ([#4679](https://github.com/carrick-tools/carrick/issues/4679)) ([6e00de1](https://github.com/carrick-tools/carrick/commit/6e00de19bd6072afa592f2f7fca709562bf4c0f8))
* **engine:** one wire rule and the judge's tolerances for the held check; site finder action (S1) ([#4527](https://github.com/carrick-tools/carrick/issues/4527)) ([116e0e3](https://github.com/carrick-tools/carrick/commit/116e0e31c78588ff53066d2a37b17ff95d7a2f0f))
* **facts:** a fn or op line names the callers proven on disk and counts the rest ([#5185](https://github.com/carrick-tools/carrick/issues/5185)) ([25222d1](https://github.com/carrick-tools/carrick/commit/25222d150aad97afd20bfd83e7f53dae3c929a8b))
* **facts:** contract line and chain line on by default; off with "0" ([#4664](https://github.com/carrick-tools/carrick/issues/4664)) ([24d1508](https://github.com/carrick-tools/carrick/commit/24d1508f41e5080b92727b430ee45c194e1ba6ba))
* **facts:** name a changed file's caller at its moved line ([#5195](https://github.com/carrick-tools/carrick/issues/5195)) ([2e0d903](https://github.com/carrick-tools/carrick/commit/2e0d90301733d612288fe7432af31f553db3c7aa))
* **facts:** name the caller files when no caller can be proven ([#5199](https://github.com/carrick-tools/carrick/issues/5199)) ([f2a8089](https://github.com/carrick-tools/carrick/commit/f2a80890e89f11775ea0928149fb7362f8da224e))
* **facts:** say what a route in another repo accepts when its client file is read ([#5210](https://github.com/carrick-tools/carrick/issues/5210)) ([568730d](https://github.com/carrick-tools/carrick/commit/568730d0ff58a0e65f9152e17a31162a6897a9fd))
* **facts:** say when an edit leaves a stored route or call site unwritten ([#5238](https://github.com/carrick-tools/carrick/issues/5238)) ([d6002b7](https://github.com/carrick-tools/carrick/commit/d6002b74b45452816b556f67c780ca215dd9037f))
* **facts:** the laptop hook prints request-direction contract lines (A6-L) ([#4646](https://github.com/carrick-tools/carrick/issues/4646)) ([09ffad0](https://github.com/carrick-tools/carrick/commit/09ffad0d0dd04f565834c4cf850e757717052567))
* **facts:** the request line follows its own response line, and new code that calls the sender reaches it ([#5212](https://github.com/carrick-tools/carrick/issues/5212)) ([ae70b82](https://github.com/carrick-tools/carrick/commit/ae70b821742e388231fcebabe808979319d31ed8))
* **held:** an early break's sentence is true for the edited side ([#4767](https://github.com/carrick-tools/carrick/issues/4767)) ([a5c9d40](https://github.com/carrick-tools/carrick/commit/a5c9d4040359e527d36eab5a9b636523744201cf))
* **held:** cap live worktree slots, add an off switch (T3) ([#5117](https://github.com/carrick-tools/carrick/issues/5117)) ([d5192fa](https://github.com/carrick-tools/carrick/commit/d5192fa9082d47284cfd77ed993854dabdc5aad7))
* **held:** check a route whose reply already differs from its caller's type, leaving out the properties that differ ([#5277](https://github.com/carrick-tools/carrick/issues/5277)) ([d5b9558](https://github.com/carrick-tools/carrick/commit/d5b95587d6521c6f75604f468d616f30713b4646))
* **held:** check what a route accepts, from its callers' sent types ([#5287](https://github.com/carrick-tools/carrick/issues/5287)) ([06ad66f](https://github.com/carrick-tools/carrick/commit/06ad66f9dc73dfe4150580150bc0cdb636125655))
* **held:** clone main's shadow for a worktree ([#5114](https://github.com/carrick-tools/carrick/issues/5114)) ([21ebeef](https://github.com/carrick-tools/carrick/commit/21ebeefd02680a84cf41c0df76e31be916c9df31))
* **held:** fact store and check overlay for GraphQL send-form rows (L-G1a) ([#4681](https://github.com/carrick-tools/carrick/issues/4681)) ([3eed7dd](https://github.com/carrick-tools/carrick/commit/3eed7dd67d7949d6d578a069cc4950d6746d92cf))
* **held:** one LSP framer and the Engine interface (part 3 T3) ([#4492](https://github.com/carrick-tools/carrick/issues/4492)) ([af9fa95](https://github.com/carrick-tools/carrick/commit/af9fa95f1c4b42b30f44032a8e52791e2b40996c))
* **held:** place checks at the producer's send positions and read them in the runtime (part 3 L1 + L2) ([#4528](https://github.com/carrick-tools/carrick/issues/4528)) ([ad399c2](https://github.com/carrick-tools/carrick/commit/ad399c2eed31b02ef88bb1ca91f2b354229422eb))
* **held:** place, arm and attribute route checks (part 3 T4) ([#4489](https://github.com/carrick-tools/carrick/issues/4489)) ([df86d80](https://github.com/carrick-tools/carrick/commit/df86d80be0e6bb20867153e9d51578cd08e8318a))
* **held:** serve a worktree edit from a clone of main's shadow ([#5038](https://github.com/carrick-tools/carrick/issues/5038) T2) ([#5115](https://github.com/carrick-tools/carrick/issues/5115)) ([0a854d9](https://github.com/carrick-tools/carrick/commit/0a854d9bccb1bf297d048505c3b1e9baf8ba2ade))
* **held:** show what the compiler check does not check ([#4897](https://github.com/carrick-tools/carrick/issues/4897)) ([ccc346f](https://github.com/carrick-tools/carrick/commit/ccc346f88bb6a21af2e34a04f834750f45ae2243))
* **held:** the compiler check is on by default ([#4910](https://github.com/carrick-tools/carrick/issues/4910)) ([49fde03](https://github.com/carrick-tools/carrick/commit/49fde0343c1a602da53371ed831363b9003f3b5b))
* **held:** the daemon knows its build; a daemon of another build is replaced ([#4629](https://github.com/carrick-tools/carrick/issues/4629)) ([9109967](https://github.com/carrick-tools/carrick/commit/9109967cc95800f126c13a3f645edcc7c46aaaee))
* **held:** the daemon's request log names where each answer's time went ([#4563](https://github.com/carrick-tools/carrick/issues/4563)) ([2f69eac](https://github.com/carrick-tools/carrick/commit/2f69eac8aa2a7d3018be1aa47b90d3cca117adf8))
* **held:** the early answer states a socket emit break and the re-check confirms it ([#4777](https://github.com/carrick-tools/carrick/issues/4777)) ([24d9e0d](https://github.com/carrick-tools/carrick/commit/24d9e0daaff25f0327177126b7cc7ff97ca2d600))
* **held:** the early check reads a socket emit against the listener's type ([#4766](https://github.com/carrick-tools/carrick/issues/4766)) ([e880455](https://github.com/carrick-tools/carrick/commit/e88045546f0ff70c0597e69063675701f5b0d628))
* **held:** the held compiler arms GraphQL resolver rows; early answer joins part 2 by label (L-G1b) ([#4684](https://github.com/carrick-tools/carrick/issues/4684)) ([b941486](https://github.com/carrick-tools/carrick/commit/b941486a022b696743152f4b0bc49cc37f38e0ac))
* **held:** the store query and join a socket early check will read (unwired) ([#4758](https://github.com/carrick-tools/carrick/issues/4758)) ([2fcff1e](https://github.com/carrick-tools/carrick/commit/2fcff1ece66b53ba13c62d838f6d57068d6e0423))
* **hook:** a dropped fact-line candidate saves its stop word ([#4607](https://github.com/carrick-tools/carrick/issues/4607)) ([67e3c51](https://github.com/carrick-tools/carrick/commit/67e3c513e038bc8428fb6bdbb6288cfb5612ddf1))
* **hook:** a similar row says which repo it is in and whether this machine has it ([#4549](https://github.com/carrick-tools/carrick/issues/4549)) ([fa0e0be](https://github.com/carrick-tools/carrick/commit/fa0e0be189ee06e2be9d05d14428de04407b7eee))
* **hook:** name the line that caused a break when it is in another file ([#5283](https://github.com/carrick-tools/carrick/issues/5283)) ([fa82c16](https://github.com/carrick-tools/carrick/commit/fa82c160e45983ae8b8dbab184feb04c4fefa60f))
* **hooks:** one entry with an early answer; the held lane deleted (B1) ([#4623](https://github.com/carrick-tools/carrick/issues/4623)) ([a98fc96](https://github.com/carrick-tools/carrick/commit/a98fc96cacc2301d0205b2cf576abeefe8b98a91))
* **hooks:** state which index each part reads, and start the move on a new fact file (Refs [#3434](https://github.com/carrick-tools/carrick/issues/3434)) ([#4596](https://github.com/carrick-tools/carrick/issues/4596)) ([0b1db2c](https://github.com/carrick-tools/carrick/commit/0b1db2c562e96a7404397f8395691e27d364fa3f))
* **hooks:** the compiler engine's verdict rides part 2's late carrier (part 3 T9) ([#4564](https://github.com/carrick-tools/carrick/issues/4564)) ([6b888cd](https://github.com/carrick-tools/carrick/commit/6b888cda44975a7e0940dba3e173db3e1d2fc29d))
* **hook:** tell an agent in a linked worktree where the rules file is ([#5134](https://github.com/carrick-tools/carrick/issues/5134)) ([#5136](https://github.com/carrick-tools/carrick/issues/5136)) ([24deb4d](https://github.com/carrick-tools/carrick/commit/24deb4d20d1d5413ffd90d74d96329df9ea4b8ab))
* **hook:** the re-check confirms an early call item by its place ([#4769](https://github.com/carrick-tools/carrick/issues/4769)) ([d3af5f0](https://github.com/carrick-tools/carrick/commit/d3af5f021a5b3a964f013e32cb965eb8fc5d7719))
* **init:** a task skill new in a release reaches an existing install ([#4893](https://github.com/carrick-tools/carrick/issues/4893)) ([4e187ed](https://github.com/carrick-tools/carrick/commit/4e187edb487b372f0dad7e22197ad523bb044223))
* **init:** allow Carrick's MCP tools in the settings file that holds its hooks ([#4899](https://github.com/carrick-tools/carrick/issues/4899)) ([b9a5521](https://github.com/carrick-tools/carrick/commit/b9a5521db9f51b72d6c9e956e93fb30fe48f74ff))
* **init:** connect Codex to Carrick's MCP server with its own command ([#4901](https://github.com/carrick-tools/carrick/issues/4901)) ([cab49c8](https://github.com/carrick-tools/carrick/commit/cab49c8c9e96b6e24ce672e16e44fb97999b7bbc))
* **init:** connect Devin Desktop and Antigravity to the MCP server ([#5258](https://github.com/carrick-tools/carrick/issues/5258)) ([a246c26](https://github.com/carrick-tools/carrick/commit/a246c263a7417221dfd75c564486a06f8bad4332))
* **init:** keep init's own files out of git in a single repo ([#4888](https://github.com/carrick-tools/carrick/issues/4888)) ([b78881e](https://github.com/carrick-tools/carrick/commit/b78881e43b5864c3453e9f313d668d42cc240716))
* **init:** one line in AGENTS.md and CLAUDE.md, the rules in .carrick/RULES.md ([#5064](https://github.com/carrick-tools/carrick/issues/5064)) ([7200b40](https://github.com/carrick-tools/carrick/commit/7200b4016f913e63b0adbd79f79d52507e5ff948))
* **init:** set up only the coding agent this developer uses, and say what init writes, hides and allows ([#4984](https://github.com/carrick-tools/carrick/issues/4984)) ([e3da910](https://github.com/carrick-tools/carrick/commit/e3da91037efbaf96c249fe55ca8e8941c00b880d))
* **lister:** mark abstract construct signatures ([#4626](https://github.com/carrick-tools/carrick/issues/4626)) ([d1e7160](https://github.com/carrick-tools/carrick/commit/d1e71604e66641a006f27f9b075103ca7c6fd27a))
* **local-mode:** carrick held-programs prints each service's program init ([#4494](https://github.com/carrick-tools/carrick/issues/4494)) ([68ac82e](https://github.com/carrick-tools/carrick/commit/68ac82e4008de02549d0e08a144799c323fd8b65))
* **local-mode:** held-compiler daemon lifecycle (part 3 T5a) ([#4508](https://github.com/carrick-tools/carrick/issues/4508)) ([b4494e8](https://github.com/carrick-tools/carrick/commit/b4494e8b28f67f9d57ea6f4a6c080dc5267eec5b))
* **local-mode:** held-compiler request path (part 3 T5b) ([#4518](https://github.com/carrick-tools/carrick/issues/4518)) ([bd6f420](https://github.com/carrick-tools/carrick/commit/bd6f42083a86d0d40f2a59556d93233d1ab70b1f))
* **local-mode:** part 2 does not repeat a part-3 line (part 3 T7) ([#4557](https://github.com/carrick-tools/carrick/issues/4557)) ([6f026bc](https://github.com/carrick-tools/carrick/commit/6f026bc64033220335577663d6d3f092bab0cbe3))
* **local-mode:** the held compiler's line in the post-edit hook (part 3 T6) ([#4522](https://github.com/carrick-tools/carrick/issues/4522)) ([bde9f21](https://github.com/carrick-tools/carrick/commit/bde9f2115e08664a24f58230a7dad99b1522e99b))
* **local:** a hosted move rebuilds the local read model in the same run ([#4649](https://github.com/carrick-tools/carrick/issues/4649)) ([0ff143b](https://github.com/carrick-tools/carrick/commit/0ff143b226e269b3e973f4306f57d27f89b1a3a9))
* **lsp:** callers lens for functions and types used from other services ([#5226](https://github.com/carrick-tools/carrick/issues/5226)) ([1b635b0](https://github.com/carrick-tools/carrick/commit/1b635b040d45e7b2a39fc1cca3233216e266032f))
* **lsp:** the editor shows the compiler engine's break on save ([#878](https://github.com/carrick-tools/carrick/issues/878)) ([#5232](https://github.com/carrick-tools/carrick/issues/5232)) ([b107d69](https://github.com/carrick-tools/carrick/commit/b107d69ee77004416a1687fe3e408b65db505b4f))
* **matched-pass:** keep a type the change cannot reach ([#5358](https://github.com/carrick-tools/carrick/issues/5358)) ([daba813](https://github.com/carrick-tools/carrick/commit/daba81303a800830ec586fea54c2d6871e801abe))
* **matched-pass:** type each end of a carrick.matched/2 record (T-S1) ([#5057](https://github.com/carrick-tools/carrick/issues/5057)) ([54027a6](https://github.com/carrick-tools/carrick/commit/54027a6b2d0212a057c1eb678f262bd728525c1d))
* **matched:** the type stage and judge read a GraphQL field pair (SB4-1a) ([#5007](https://github.com/carrick-tools/carrick/issues/5007)) ([1589689](https://github.com/carrick-tools/carrick/commit/15896898c758443875d4b543da55324b8bddea04))
* **model_carry:** carry an edited file's GraphQL, pub/sub and dispatch rows ([#4713](https://github.com/carrick-tools/carrick/issues/4713)) ([af33a43](https://github.com/carrick-tools/carrick/commit/af33a43eca3c1b6849136aa73a976cb3fae1b1b6))
* **npm:** chain line (Edit and Read) names every other-service caller with its expected type ([#5044](https://github.com/carrick-tools/carrick/issues/5044)) ([a03c20c](https://github.com/carrick-tools/carrick/commit/a03c20c1e58aff8e2d0af69c7efb3ea6fe0f9484))
* **npm:** edit-time fact lines show possible pairs a model found ([#4990](https://github.com/carrick-tools/carrick/issues/4990)) ([c496f79](https://github.com/carrick-tools/carrick/commit/c496f7968c2dd539c92c0b31947e897bc82e25de))
* **npm:** send daily hook usage counts after a one-time notice ([#5084](https://github.com/carrick-tools/carrick/issues/5084)) ([63fea6f](https://github.com/carrick-tools/carrick/commit/63fea6f79f0a4b924d2e949da3bce3dcfccae003))
* **pr-check:** a PR run takes main's saved implementations answers for calls its change cannot move ([#5417](https://github.com/carrick-tools/carrick/issues/5417)) ([f6b3948](https://github.com/carrick-tools/carrick/commit/f6b3948cb1f48b1b45e2b8d5db83f218ff991cba))
* **pr-check:** a PR run takes main's saved library verdicts and asks no definitions for carried aliases ([#5426](https://github.com/carrick-tools/carrick/issues/5426)) ([e808fc5](https://github.com/carrick-tools/carrick/commit/e808fc521498fa5a22f9c8e7afc891ea64f9ed94))
* **pr-result:** count edited-file rows a no-model carry did not carry (carrick[#4768](https://github.com/carrick-tools/carrick/issues/4768)) ([#4787](https://github.com/carrick-tools/carrick/issues/4787)) ([a41d0d6](https://github.com/carrick-tools/carrick/commit/a41d0d6ed433fc15966a8e52f616e44e26b5c8a9))
* **reach:** a changed JSON module reaches its importers instead of going whole ([#5377](https://github.com/carrick-tools/carrick/issues/5377)) ([1d6ded4](https://github.com/carrick-tools/carrick/commit/1d6ded4a2992ee8184027d047e81541f9b15db62))
* **reach:** write the per-service reach line at info, with where a repo input moved ([#5400](https://github.com/carrick-tools/carrick/issues/5400)) ([e470d7d](https://github.com/carrick-tools/carrick/commit/e470d7d0a4eb01716b77b9d0e52a9b602c46539f))
* **recheck:** one "this service's copy is current" rule for both checks ([#4634](https://github.com/carrick-tools/carrick/issues/4634)) ([02ae5c2](https://github.com/carrick-tools/carrick/commit/02ae5c2050c93566ae8616f4d96875dd0d3de0ae))
* **release:** ship the type reasons list with the pinned matcher ([#4231](https://github.com/carrick-tools/carrick/issues/4231) T2b) ([#4317](https://github.com/carrick-tools/carrick/issues/4317)) ([e72406c](https://github.com/carrick-tools/carrick/commit/e72406c9353e8485a8ebe95ebd6deff892fc0f0f))
* **request_summary:** a callback an in-repo runner runs is named at the run or the handing call ([#5317](https://github.com/carrick-tools/carrick/issues/5317)) ([b74c794](https://github.com/carrick-tools/carrick/commit/b74c794e05f40d5e5dee2e29d2c7323ec0d464ae))
* **request-summary:** the instance walk keeps own-factory calls (QW-2a) ([#4579](https://github.com/carrick-tools/carrick/issues/4579)) ([6e31c24](https://github.com/carrick-tools/carrick/commit/6e31c24dd20d3020aa0b4cde364dfcfe56c2d684))
* save non-budget unchecked library checks as label_unchecked ([#4162](https://github.com/carrick-tools/carrick/issues/4162)) ([#4169](https://github.com/carrick-tools/carrick/issues/4169)) ([4934ee9](https://github.com/carrick-tools/carrick/commit/4934ee93d926e0084a61af26d79e15eea165b12a))
* **scan:** a client made on an env base the repo serves makes that base internal ([#4846](https://github.com/carrick-tools/carrick/issues/4846)) ([8ad1135](https://github.com/carrick-tools/carrick/commit/8ad113523d938afb6661f7e167a6f3742f9f6d5f))
* **scan:** count rows an edited file did not carry, per reason ([#4749](https://github.com/carrick-tools/carrick/issues/4749)) ([#4765](https://github.com/carrick-tools/carrick/issues/4765)) ([2364e48](https://github.com/carrick-tools/carrick/commit/2364e48610a991da3e5fbb5ddf3c19d3ae1ef51b))
* **scan:** fill a carried service from its stored walk rows (K-S2, stacked on [#5382](https://github.com/carrick-tools/carrick/issues/5382)) ([#5427](https://github.com/carrick-tools/carrick/issues/5427)) ([1b045a0](https://github.com/carrick-tools/carrick/commit/1b045a03b83994bc7607677e12bf420e7c573554))
* **scanner:** a claim row reads injected, caller parameters render, quotes tolerate whitespace (R11a) ([#5544](https://github.com/carrick-tools/carrick/issues/5544)) ([e34a0c7](https://github.com/carrick-tools/carrick/commit/e34a0c795eb2ce89642e71bd61ab4cacd192044c))
* **scanner:** a key read off a loop head over a stated list of objects is each element's ([#4266](https://github.com/carrick-tools/carrick/issues/4266)) ([#4323](https://github.com/carrick-tools/carrick/issues/4323)) ([a298624](https://github.com/carrick-tools/carrick/commit/a29862466a4433d57486111a948f95d1664bd3e3))
* **scanner:** an unresolved claim row pairs with nothing (W3) ([#5535](https://github.com/carrick-tools/carrick/issues/5535)) ([7ab0c2e](https://github.com/carrick-tools/carrick/commit/7ab0c2e6ba44a97024f018e3aa236d14b193caf7))
* **scanner:** decide which files a change reaches once per re-read service, on push runs too ([#5353](https://github.com/carrick-tools/carrick/issues/5353)) ([4eb7fbb](https://github.com/carrick-tools/carrick/commit/4eb7fbb794516d5c5a832e0add5a47cc1960869f))
* **scanner:** empty similar list when the best row scores under 0.30 ([#4551](https://github.com/carrick-tools/carrick/issues/4551)) ([f2f1b26](https://github.com/carrick-tools/carrick/commit/f2f1b26c1034ae3cce883801d6a166037d79859b))
* **scanner:** keep position rows for the cloud runner when it asks (L8) ([#5004](https://github.com/carrick-tools/carrick/issues/5004)) ([ec5c9e5](https://github.com/carrick-tools/carrick/commit/ec5c9e5eebfd6dfeb51a3f9059f39b50314ab067))
* **scanner:** list the helpers waiting call sites stop on (claim_queue) ([#5525](https://github.com/carrick-tools/carrick/issues/5525)) ([dbe151f](https://github.com/carrick-tools/carrick/commit/dbe151f70a749979e5b4994243d9b87f996f1783))
* **scanner:** question statuses as stop words on waiting sites; message and socket claim cases ([#5532](https://github.com/carrick-tools/carrick/issues/5532)) ([#5543](https://github.com/carrick-tools/carrick/issues/5543)) ([fbb7700](https://github.com/carrick-tools/carrick/commit/fbb770089de1717e0aabb68e964f763bb2acedb5))
* **scanner:** read a wrapper of another package where it stands, so its call sites join the queue ([#5540](https://github.com/carrick-tools/carrick/issues/5540)) ([a82b814](https://github.com/carrick-tools/carrick/commit/a82b814770345d9e61019ac5bbf2ec6a7dee5e8b))
* **scanner:** read kept wrapper answers on every run; hold back a changed wrapper's rows from the PR delta; reader-off switch ([#5541](https://github.com/carrick-tools/carrick/issues/5541)) ([8fcfd5b](https://github.com/carrick-tools/carrick/commit/8fcfd5b8adc7152f38222d686580a7b0ff0a3c51))
* **scanner:** save a call made through a listed client into a never-asked package as package_unmatched ([#4839](https://github.com/carrick-tools/carrick/issues/4839)) ([ab0cfc6](https://github.com/carrick-tools/carrick/commit/ab0cfc6e7e8a1f8edc3a9c2ea4b846266badbd27))
* **scanner:** save handler_not_located on a GraphQL root field no reader places ([#3989](https://github.com/carrick-tools/carrick/issues/3989)) ([#4168](https://github.com/carrick-tools/carrick/issues/4168)) ([b5de43a](https://github.com/carrick-tools/carrick/commit/b5de43a1499b140e79767d56f26c2e103ffcb899))
* **scanner:** say where a re-read service's time goes ([#5371](https://github.com/carrick-tools/carrick/issues/5371)) ([3eff706](https://github.com/carrick-tools/carrick/commit/3eff706ddbb0044ec77be6fd8f68c0ef3a880352))
* **scanner:** skip minified files before the scan reads them ([#5178](https://github.com/carrick-tools/carrick/issues/5178)) ([c840050](https://github.com/carrick-tools/carrick/commit/c840050994af865e5841cb19c76a0b8a61ba80b2))
* **scanner:** state functions served one per folder as fact rows (named-function P1) ([#4829](https://github.com/carrick-tools/carrick/issues/4829)) ([cf6c332](https://github.com/carrick-tools/carrick/commit/cf6c33273c3cce103ff3f77acb6df3f34142c8c6))
* **scanner:** state rows from kept house claims at the sites that wait on their wrapper (W2, first half) ([#5533](https://github.com/carrick-tools/carrick/issues/5533)) ([eb0b5b3](https://github.com/carrick-tools/carrick/commit/eb0b5b3efb9634aa120718880169f8e1d9a895d1))
* **scanner:** the engine pass over a model's pairs (__matched-pass) ([#4986](https://github.com/carrick-tools/carrick/issues/4986)) ([d46b627](https://github.com/carrick-tools/carrick/commit/d46b627557a4abd5a82c51c9d75045c85b7318a4))
* **scanner:** the text reader reads block and nested locals ([#3794](https://github.com/carrick-tools/carrick/issues/3794) T2) ([#3835](https://github.com/carrick-tools/carrick/issues/3835)) ([aa6f3df](https://github.com/carrick-tools/carrick/commit/aa6f3df10bb08afc547350d44642f000c59624a9))
* **scanner:** the value readers read block entries and functions declared in a body ([#3794](https://github.com/carrick-tools/carrick/issues/3794) T3) ([#3837](https://github.com/carrick-tools/carrick/issues/3837)) ([6061b1f](https://github.com/carrick-tools/carrick/commit/6061b1f08640a4e8de68c5d0b90322766c4b75df))
* **sidecar:** capture emits, writes and self-checks only what the surface reaches ([#5499](https://github.com/carrick-tools/carrick/issues/5499)) ([768a1d7](https://github.com/carrick-tools/carrick/commit/768a1d7edbb65f8009708a58d89b4f93def9503e))
* **sidecar:** carrick __tsq compiler tools from the engine's loader ([#5522](https://github.com/carrick-tools/carrick/issues/5522)) ([f99c002](https://github.com/carrick-tools/carrick/commit/f99c002b3750209e740d3bbd9e9cc57ae32a95f6))
* **sidecar:** CARRICK_TYPE_ENGINE=tsrs-all lets the tsrs engine answer projects that are not Deno ([#5567](https://github.com/carrick-tools/carrick/issues/5567)) ([#5569](https://github.com/carrick-tools/carrick/issues/5569)) ([cecc995](https://github.com/carrick-tools/carrick/commit/cecc9954e1a01f404aff94e035b53644c63c2cc9))
* **sidecar:** compiler engine takes a diff's changed files on a built program ([#5420](https://github.com/carrick-tools/carrick/issues/5420)) ([842771d](https://github.com/carrick-tools/carrick/commit/842771dac58f28981398adbce2d7a6aeaa21f4f5))
* **sidecar:** list the type sides matched pairs wait on in the blob (type_queue) ([#5523](https://github.com/carrick-tools/carrick/issues/5523)) ([03eac02](https://github.com/carrick-tools/carrick/commit/03eac02f2f093c9aa8da14592bbecd1630bbd3bf))
* **sidecar:** log capture stages and the type stage's split at info level ([#5351](https://github.com/carrick-tools/carrick/issues/5351)) ([46e9781](https://github.com/carrick-tools/carrick/commit/46e9781edfffa091536fff213acd03405941a7b1))
* **sidecar:** one list of type reasons, read by the engine and Rust (carrick[#4231](https://github.com/carrick-tools/carrick/issues/4231)) ([#4313](https://github.com/carrick-tools/carrick/issues/4313)) ([6a24210](https://github.com/carrick-tools/carrick/commit/6a24210f74fda3da45c0c819886e6dd0058948a3))
* **sidecar:** position_rows program_files (walk P4 part 1) ([#5449](https://github.com/carrick-tools/carrick/issues/5449)) ([d886802](https://github.com/carrick-tools/carrick/commit/d886802a5ff8146e2ab16c2231fd44e208dbe73e))
* **sidecar:** publish the request rules as declarations beside the message rules ([#5286](https://github.com/carrick-tools/carrick/issues/5286)) ([6d0e13b](https://github.com/carrick-tools/carrick/commit/6d0e13bcc0d1f18ff70f40db770ba6ab2bc46595)), closes [#5284](https://github.com/carrick-tools/carrick/issues/5284)
* **sidecar:** read a queued side's type at the place a model found, as a stated type (T3) ([#5528](https://github.com/carrick-tools/carrick/issues/5528)) ([5196b6b](https://github.com/carrick-tools/carrick/commit/5196b6b37216668c64985fe99228e21761faa93f))
* **sidecar:** the capture stage line says how much of the stub the surface reaches ([#5480](https://github.com/carrick-tools/carrick/issues/5480)) ([e85862b](https://github.com/carrick-tools/carrick/commit/e85862b7b2467eab333b6db9920332d76ec0e683))
* **sidecar:** type stage and judge over a given list of call-to-server pairs ([#4977](https://github.com/carrick-tools/carrick/issues/4977)) ([129157b](https://github.com/carrick-tools/carrick/commit/129157be66f735605066ad5ac17bead4c9931596))
* **sidecar:** word a sent type wider than the expected one (open leaf note) ([#4685](https://github.com/carrick-tools/carrick/issues/4685)) ([#4692](https://github.com/carrick-tools/carrick/issues/4692)) ([3e7e2dd](https://github.com/carrick-tools/carrick/commit/3e7e2dd1718975205a4dc065383aa2a47805577f))
* **sidecar:** write the shadow in process under CARRICK_TYPE_ENGINE=tsrs ([#5429](https://github.com/carrick-tools/carrick/issues/5429)) ([2ae45c1](https://github.com/carrick-tools/carrick/commit/2ae45c15daf698ca778fc7ae469f59befba2785e))
* **skills:** census v2 and the carrick-audit task skill ([#4822](https://github.com/carrick-tools/carrick/issues/4822)) ([41774f7](https://github.com/carrick-tools/carrick/commit/41774f74a042014091d26eca1c4cc60bcff7f180))
* **skills:** drift proves in source whether a difference can break; census looks up every endpoint's callers ([#5130](https://github.com/carrick-tools/carrick/issues/5130)) ([23a31c5](https://github.com/carrick-tools/carrick/commit/23a31c580959b04620d3fe418a0bf48f453fac6d))
* **skills:** make carrick-audit a full audit that states its cost first ([#5127](https://github.com/carrick-tools/carrick/issues/5127)) ([c72d3b9](https://github.com/carrick-tools/carrick/commit/c72d3b95e88c8cf6f05c4bef9c3d9cc50e51498c))
* **skills:** the audit says who each fix item reaches, maps what leaves the system, and groups its fix list ([#5478](https://github.com/carrick-tools/carrick/issues/5478)) ([ccd21cf](https://github.com/carrick-tools/carrick/commit/ccd21cf06d15e094fe3a800b86ac9d2be6d52baf))
* **skills:** the whole-project duplicate ask loads carrick-audit; reuse keeps the targeted check ([#5132](https://github.com/carrick-tools/carrick/issues/5132)) ([7f1f801](https://github.com/carrick-tools/carrick/commit/7f1f801d1da1e247a7af014cf35f52730f3d517e))
* type a GraphQL call from the served schema when its generated module is absent ([#5500](https://github.com/carrick-tools/carrick/issues/5500)) ([#5508](https://github.com/carrick-tools/carrick/issues/5508)) ([0cfc510](https://github.com/carrick-tools/carrick/commit/0cfc51060d79670d0bba446c05ffd62c53203752))
* **walk:** say in one info line why a pull request run walks a service whole ([#5489](https://github.com/carrick-tools/carrick/issues/5489)) ([499551a](https://github.com/carrick-tools/carrick/commit/499551a07bb6a0178a215d65c272ae242471b19a))


### Bug Fixes

* "called from N other files" counts calls written at the top of a file or in a callback ([#5050](https://github.com/carrick-tools/carrick/issues/5050)) ([988391b](https://github.com/carrick-tools/carrick/commit/988391b7843ffdeccbc36a316e9b8cbcb3c2c6eb)), closes [#5041](https://github.com/carrick-tools/carrick/issues/5041)
* a .carrick folder with no index is not a workspace, and the Deno read writes nothing into a service folder ([#5028](https://github.com/carrick-tools/carrick/issues/5028)) ([ef06eb8](https://github.com/carrick-tools/carrick/commit/ef06eb89bfb64e62113da666662a3102d16a1c9b))
* a checkout whose folder name differs from the repo's gets its compiler engine and fact lines (origin match) ([#5027](https://github.com/carrick-tools/carrick/issues/5027)) ([f1ed11d](https://github.com/carrick-tools/carrick/commit/f1ed11de3be2872bbf9bf0d4690a0ab945149293))
* a file in a git worktree is never judged by the main checkout's compiler engine, and the session is told once ([#5040](https://github.com/carrick-tools/carrick/issues/5040)) ([b28495b](https://github.com/carrick-tools/carrick/commit/b28495b40035d280e15299b2d014443926b8d537))
* a re-check names a stale service only when it pairs with or reads the edited file ([#5061](https://github.com/carrick-tools/carrick/issues/5061)) ([775f80b](https://github.com/carrick-tools/carrick/commit/775f80bc8475be05f6056da9b51f20dbfa5f8964))
* a re-check started in a git worktree records its budget miss under that worktree, not the main checkout ([#5049](https://github.com/carrick-tools/carrick/issues/5049)) ([1401c88](https://github.com/carrick-tools/carrick/commit/1401c88a04c410402982d1b06de734b88e9389e0))
* an edit made while the compiler engine starts is checked once it is ready ([#5031](https://github.com/carrick-tools/carrick/issues/5031)) ([a503a1d](https://github.com/carrick-tools/carrick/commit/a503a1d498520fe8f61380fd6a778cb0c61acbdd))
* boundary unread and model lines say what the count is ([#5025](https://github.com/carrick-tools/carrick/issues/5025)) ([01bfb9c](https://github.com/carrick-tools/carrick/commit/01bfb9cd1b71aec86d6f5f73040af3b45f94baa6))
* **call-graph:** a call through an unproven value is a possible caller ([#5372](https://github.com/carrick-tools/carrick/issues/5372)) ([96f2f63](https://github.com/carrick-tools/carrick/commit/96f2f639620884ed42bb84ebde516a08981e3c0c))
* **call-through:** settle the fact through-row with the call-through walk ([#4078](https://github.com/carrick-tools/carrick/issues/4078)) ([#4087](https://github.com/carrick-tools/carrick/issues/4087)) ([d19beef](https://github.com/carrick-tools/carrick/commit/d19beefc30fc4bb625eb83c365549687ee80a772))
* **capture:** import a printed package type from its bare specifier ([#1855](https://github.com/carrick-tools/carrick/issues/1855)) ([#4666](https://github.com/carrick-tools/carrick/issues/4666)) ([856e4bb](https://github.com/carrick-tools/carrick/commit/856e4bb59cedddff01f404bc75e48b98cf560376))
* carrick init downloads the fact file, and a file read before it lands gets its fact lines at the next hook ([#5058](https://github.com/carrick-tools/carrick/issues/5058)) ([a9c1300](https://github.com/carrick-tools/carrick/commit/a9c1300610066efffba45cee00895f123d618882))
* **change_scope:** a carried service takes HEAD's manifest projection ([#5335](https://github.com/carrick-tools/carrick/issues/5335)) ([ece0a91](https://github.com/carrick-tools/carrick/commit/ece0a91286ff55fb3d25067e0545c220f125fdfa))
* **change_scope:** an uploading run writes every carried service at HEAD ([#5338](https://github.com/carrick-tools/carrick/issues/5338)) ([5b2c745](https://github.com/carrick-tools/carrick/commit/5b2c7452a49cd4c6842b4b47ba5c4f36f8f28399))
* **change-scope:** a missing alias target names only the paths its mapping probed ([#5346](https://github.com/carrick-tools/carrick/issues/5346)) ([d74231b](https://github.com/carrick-tools/carrick/commit/d74231b4e167f974f537680f931dc9a1688b7a07))
* **change-scope:** the root path resolves to the empty relative path ([#4569](https://github.com/carrick-tools/carrick/issues/4569)) ([#4577](https://github.com/carrick-tools/carrick/issues/4577)) ([4099bfe](https://github.com/carrick-tools/carrick/commit/4099bfea3170a634711a0ea64e6adf256f2fcb47))
* **check:** a library mark on a carried service no longer refuses the re-check ([#4811](https://github.com/carrick-tools/carrick/issues/4811)) ([04935be](https://github.com/carrick-tools/carrick/commit/04935becb556bdb96643f22f02808cefd39a0a13))
* **check:** an edited file in no service's directory is re-checked for the services that read it ([#4412](https://github.com/carrick-tools/carrick/issues/4412)) ([#4432](https://github.com/carrick-tools/carrick/issues/4432)) ([aeec991](https://github.com/carrick-tools/carrick/commit/aeec99127ed57b6f8c9ec7f49adeb7f1009d533b))
* **check:** check --changed checks a changed file in no service's roots that a service imports ([#4412](https://github.com/carrick-tools/carrick/issues/4412) T2) ([#4448](https://github.com/carrick-tools/carrick/issues/4448)) ([4f69af2](https://github.com/carrick-tools/carrick/commit/4f69af2a40be88cfcc1f791e1642f2bc92fcdc2f))
* **check:** name the calls an edit strands when a served operation changes name ([#5374](https://github.com/carrick-tools/carrick/issues/5374)) ([66e16db](https://github.com/carrick-tools/carrick/commit/66e16db1ee964419405fd8989a3057a57a6dee0b))
* **check:** read the matched answer's repo as the index's bare name ([#5005](https://github.com/carrick-tools/carrick/issues/5005)) ([605e228](https://github.com/carrick-tools/carrick/commit/605e2283404851ac3c139edc1cecadd3966dd65d))
* **claim_queue:** queue a site only where its labelled member holds an operation claim ([#5585](https://github.com/carrick-tools/carrick/issues/5585)) ([5f894d5](https://github.com/carrick-tools/carrick/commit/5f894d5b00401d36f819d344e1e77cf09ffb9196)), closes [#5583](https://github.com/carrick-tools/carrick/issues/5583)
* **cli:** a finished index run no longer points at a command the CLI does not offer ([#5095](https://github.com/carrick-tools/carrick/issues/5095)) ([168f010](https://github.com/carrick-tools/carrick/commit/168f0107aebd4c385931ee036771197de0e847bb))
* **compiler engine:** a held tsrs engine frees its recipes and facade objects and restarts at its build cap ([#5443](https://github.com/carrick-tools/carrick/issues/5443)) ([fa2905d](https://github.com/carrick-tools/carrick/commit/fa2905d2475510a22924e62fc4f2f31966de4be7))
* **compiler engine:** a warmed capture's process answers the definitions that read its stub ([#5422](https://github.com/carrick-tools/carrick/issues/5422)) ([#5432](https://github.com/carrick-tools/carrick/issues/5432)) ([7d00e8b](https://github.com/carrick-tools/carrick/commit/7d00e8b839f4c2ea059fa6234e1f5d0871aa3642))
* **compiler engine:** an RPC procedure's wire form is unknown until its transformer is ([#4402](https://github.com/carrick-tools/carrick/issues/4402)) ([#4487](https://github.com/carrick-tools/carrick/issues/4487)) ([6a6c8b8](https://github.com/carrick-tools/carrick/commit/6a6c8b8b28e5008e81ad446c1b4a3c8384a86838))
* **compiler engine:** tsrs lists inherited members and reads DOM text as TypeScript 6 does ([#5436](https://github.com/carrick-tools/carrick/issues/5436)) ([#5450](https://github.com/carrick-tools/carrick/issues/5450)) ([dbff7ea](https://github.com/carrick-tools/carrick/commit/dbff7ea73fc4dc3cfe096b67047326eb94629329))
* **compiler engine:** verify an of-make on its instance receiver (T1, [#3534](https://github.com/carrick-tools/carrick/issues/3534)) ([#4512](https://github.com/carrick-tools/carrick/issues/4512)) ([9de3a79](https://github.com/carrick-tools/carrick/commit/9de3a79d840fc86f256a9ade44830735c840690f))
* **decided-sites:** a socket receive whose label states no handler reads it from the call ([#4740](https://github.com/carrick-tools/carrick/issues/4740)) ([4dec240](https://github.com/carrick-tools/carrick/commit/4dec2409fb0aee3a95a3a941c274820b4f926fbc))
* **decided-sites:** maker-bound names read through the resolver's caller chain (B10-2c1) ([#4571](https://github.com/carrick-tools/carrick/issues/4571)) ([4d8e709](https://github.com/carrick-tools/carrick/commit/4d8e709999315cd5eb1072f870c6ce57855e7ab1))
* **decided-sites:** the site path's name walk reads the resolver's pieces (B10-2b) ([#4582](https://github.com/carrick-tools/carrick/issues/4582)) ([2105c57](https://github.com/carrick-tools/carrick/commit/2105c57b245f93870ef70ef2782fed4a2ff2eba5))
* **derive:** a workspace nested below the repo root adds its members as services ([#4967](https://github.com/carrick-tools/carrick/issues/4967)) ([2defa96](https://github.com/carrick-tools/carrick/commit/2defa9673bfd2f51806a0965d08f49f86cec1572))
* **discovery:** a call whose op check came back unchecked says unanswered ([#4473](https://github.com/carrick-tools/carrick/issues/4473)) ([#4490](https://github.com/carrick-tools/carrick/issues/4490)) ([e736781](https://github.com/carrick-tools/carrick/commit/e736781ce05b149f01d4158ed2f946efc986dc70))
* **discovery:** a stop in a sibling's function beside an end is saved at the call ([#4474](https://github.com/carrick-tools/carrick/issues/4474)) ([#4504](https://github.com/carrick-tools/carrick/issues/4504)) ([34db18f](https://github.com/carrick-tools/carrick/commit/34db18f4cb7365559fdc1ced7460ab141c32dcb7))
* **discovery:** ask the verifier about a labelled member a re-exported class lands in ([#4882](https://github.com/carrick-tools/carrick/issues/4882)) ([66c768d](https://github.com/carrick-tools/carrick/commit/66c768da3aa8ebcb101f1b0a91932f4f801003b6))
* **discovery:** bound one top-level builder read at 50,000 steps ([#3766](https://github.com/carrick-tools/carrick/issues/3766)) ([#4813](https://github.com/carrick-tools/carrick/issues/4813)) ([a0008ef](https://github.com/carrick-tools/carrick/commit/a0008efb69bd89beeba49b53f334a169525894ff))
* **editor:** last-check list marks broken routes, reason on its own line, repeats counted ([#5296](https://github.com/carrick-tools/carrick/issues/5296)) ([56caca8](https://github.com/carrick-tools/carrick/commit/56caca828a5cee0f0ed811113fde676bb7701125))
* **editor:** no index row outside the workspace; picker placeholder is the lens title ([#5244](https://github.com/carrick-tools/carrick/issues/5244)) ([2f5bb2d](https://github.com/carrick-tools/carrick/commit/2f5bb2df9a8b64102d9545a5659dae9cfac5216c))
* **editor:** one diagnostics channel per client; relative paths in the callers picker ([#5269](https://github.com/carrick-tools/carrick/issues/5269)) ([82e09b5](https://github.com/carrick-tools/carrick/commit/82e09b548871a0c0b9c46b37faea1bd420ad425e))
* **engine:** a death at the capture keeps a typed stored index too ([#4145](https://github.com/carrick-tools/carrick/issues/4145)) ([#4817](https://github.com/carrick-tools/carrick/issues/4817)) ([2993c0d](https://github.com/carrick-tools/carrick/commit/2993c0dc4aaeac45607d19d77ad26d12222dfcbe))
* **engine:** a root abstain reason makes a manifest entry unknown ([#4307](https://github.com/carrick-tools/carrick/issues/4307)) ([83c9e57](https://github.com/carrick-tools/carrick/commit/83c9e57439c6e98eb4bf75dbc52b9c17369830fb))
* **engine:** exit only after stdout has drained ([#4683](https://github.com/carrick-tools/carrick/issues/4683)) ([d4c0261](https://github.com/carrick-tools/carrick/commit/d4c026107b92e7bf6cc2e840e5304d9045088702))
* **engine:** never retry a service that owes only limit-refused descriptions ([#5383](https://github.com/carrick-tools/carrick/issues/5383)) ([db38a10](https://github.com/carrick-tools/carrick/commit/db38a107a076169b56af8d465efdb0dbad8e9045)), closes [#2558](https://github.com/carrick-tools/carrick/issues/2558)
* **engine:** rewrite module paths before the 320-character cut in row type text ([#5467](https://github.com/carrick-tools/carrick/issues/5467)) ([#5468](https://github.com/carrick-tools/carrick/issues/5468)) ([90506c9](https://github.com/carrick-tools/carrick/commit/90506c9336d3a3cf510ca4c1ffbaea2e47105f23))
* **engine:** stamp the compiler engine build and refuse a stale one in a checkout ([#4141](https://github.com/carrick-tools/carrick/issues/4141)) ([0c529be](https://github.com/carrick-tools/carrick/commit/0c529befe4f273dae2bf6cc8179d46052e59d3cf))
* **engine:** the analysis's own library store ask runs on a task of its own ([#4810](https://github.com/carrick-tools/carrick/issues/4810)) ([#4815](https://github.com/carrick-tools/carrick/issues/4815)) ([118b752](https://github.com/carrick-tools/carrick/commit/118b752b16bc77fbd7beb5516fe035136383fbd4))
* **engine:** time the whole program build in the program built in line ([#5378](https://github.com/carrick-tools/carrick/issues/5378)) ([585f7c5](https://github.com/carrick-tools/carrick/commit/585f7c583000fce018996e23de3ed46d7c209147))
* **event-bus:** a pub/sub site the bus pass and the model both report is a stated row ([#4754](https://github.com/carrick-tools/carrick/issues/4754)) ([0b576df](https://github.com/carrick-tools/carrick/commit/0b576df3a739e2274b8cd7578cec0199b8cbce33))
* **facts:** a folder with repos in two projects keeps the fact lines of its main project ([#5182](https://github.com/carrick-tools/carrick/issues/5182)) ([1157db8](https://github.com/carrick-tools/carrick/commit/1157db8ebd8b981967d6e9fd9d981c31a76cd7a1))
* **facts:** a repo of several services is mapped by the refresh ([#4455](https://github.com/carrick-tools/carrick/issues/4455)) ([#4457](https://github.com/carrick-tools/carrick/issues/4457)) ([56b459d](https://github.com/carrick-tools/carrick/commit/56b459d67f5cbe3e9e03f39a86d577bad19f9d42))
* **facts:** an edit that changes only comment or blank lines touches nothing ([#5177](https://github.com/carrick-tools/carrick/issues/5177)) ([689c176](https://github.com/carrick-tools/carrick/commit/689c176c80b8bec71690db7a6f1e619648c5ed1a)), closes [#5173](https://github.com/carrick-tools/carrick/issues/5173)
* **graphql:** a break the PR's own schema diff proves is introduced, not main_types_unjudged ([#4682](https://github.com/carrick-tools/carrick/issues/4682)) ([97c50bb](https://github.com/carrick-tools/carrick/commit/97c50bbd5896b920e3ab1e9e8ce82fdf5ccb93f0)), closes [#4670](https://github.com/carrick-tools/carrick/issues/4670)
* **graphql:** a clean tree states unresolved_import and drops operations no call runs (R1, P1) ([#4738](https://github.com/carrick-tools/carrick/issues/4738)) ([fba6022](https://github.com/carrick-tools/carrick/commit/fba6022b1ff19e3c116575fe7da14f434e7413b0))
* **graphql:** an enum read as a type that cannot hold a string is a break ([#4747](https://github.com/carrick-tools/carrick/issues/4747)) ([#4784](https://github.com/carrick-tools/carrick/issues/4784)) ([2e1f17b](https://github.com/carrick-tools/carrick/commit/2e1f17bf4868f87900f6cb8fe768c99dfbf31ef0))
* **graphql:** anchor a placed root field's type at its schema-keyed place ([#4733](https://github.com/carrick-tools/carrick/issues/4733)) ([0933f93](https://github.com/carrick-tools/carrick/commit/0933f93fb762948a1368d68056ccfda65adbc6e8))
* **graphql:** one GraphQL type table per service, read from the producer's root ([#4403](https://github.com/carrick-tools/carrick/issues/4403) T-B1) ([#4447](https://github.com/carrick-tools/carrick/issues/4447)) ([3f66716](https://github.com/carrick-tools/carrick/commit/3f6671690e7fcaf3e6df593de2414e19e8c3463f))
* **graphql:** place a call whose generated document import is absent at the operation its name states ([#4652](https://github.com/carrick-tools/carrick/issues/4652)) ([cfac480](https://github.com/carrick-tools/carrick/commit/cfac480e29cdafe507e8b17155fa788aaa5c99b4))
* **graphql:** serve a committed printed schema the server's code defines ([#5307](https://github.com/carrick-tools/carrick/issues/5307)) ([#5316](https://github.com/carrick-tools/carrick/issues/5316)) ([a8bee78](https://github.com/carrick-tools/carrick/commit/a8bee786b077e6d63a4c026a94b8a3fc1dcae4e2))
* **held:** a break row follows its route when lines are added or removed above it ([#5304](https://github.com/carrick-tools/carrick/issues/5304)) ([1660bbb](https://github.com/carrick-tools/carrick/commit/1660bbb3bc6ad80db7e0800edbd6f56710fc113a))
* **held:** a caller type declared in a file the producer compiles is unarmed shared_home ([#4658](https://github.com/carrick-tools/carrick/issues/4658)) ([#4902](https://github.com/carrick-tools/carrick/issues/4902)) ([36ecfb4](https://github.com/carrick-tools/carrick/commit/36ecfb4bb99590f047d40f882b339111fdf5df50))
* **held:** a check keeps its place and verdict when an edit rewrites the value a route sends ([#5267](https://github.com/carrick-tools/carrick/issues/5267)) ([ee90ea5](https://github.com/carrick-tools/carrick/commit/ee90ea5710f1eff9221e89370091604f81a46085))
* **held:** a compiler break is said once, as the edit's that caused it ([#4728](https://github.com/carrick-tools/carrick/issues/4728)) ([#4895](https://github.com/carrick-tools/carrick/issues/4895)) ([a884b84](https://github.com/carrick-tools/carrick/commit/a884b846bbdbdd6dc6ff70ba491a910c1b109cef)), closes [#4742](https://github.com/carrick-tools/carrick/issues/4742)
* **held:** a service with no compiler gives back its memory slot ([#4889](https://github.com/carrick-tools/carrick/issues/4889)) ([717664c](https://github.com/carrick-tools/carrick/commit/717664c8cb056a1b38f0b1ea45feeb3d070b3c0d))
* **held:** a worktree edit made while its slot waits for main is still checked ([#5137](https://github.com/carrick-tools/carrick/issues/5137)) ([a55f664](https://github.com/carrick-tools/carrick/commit/a55f66425b71ac71c42002adf8264a2f84b8dc69))
* **held:** an ask that finds no daemon starts one and says the check is starting ([#4939](https://github.com/carrick-tools/carrick/issues/4939)) ([#4942](https://github.com/carrick-tools/carrick/issues/4942)) ([d2db6c4](https://github.com/carrick-tools/carrick/commit/d2db6c47d79a68118734d21c5c3cd83c36ef971c))
* **held:** an early break names what this code sends and what the caller expects ([#4688](https://github.com/carrick-tools/carrick/issues/4688)) ([#4725](https://github.com/carrick-tools/carrick/issues/4725)) ([fa26145](https://github.com/carrick-tools/carrick/commit/fa2614527c2317815a3724e6feea4117c502bbd3))
* **held:** an early compiler line says which copy of the other side it read ([#4906](https://github.com/carrick-tools/carrick/issues/4906)) ([b2d2f82](https://github.com/carrick-tools/carrick/commit/b2d2f820a3d9597f510a2602432dee84c45c2fc6))
* **held:** an edit above and below a reply no longer moves its check onto another node ([#5099](https://github.com/carrick-tools/carrick/issues/5099)) ([b1a7071](https://github.com/carrick-tools/carrick/commit/b1a70719704ad959dff66298b1fdf7d5a9120666))
* **held:** arm the early check only under the judge's fit options; no absent-body drop on a response ([#4640](https://github.com/carrick-tools/carrick/issues/4640)) ([40a3ef5](https://github.com/carrick-tools/carrick/commit/40a3ef57d1216ad2fba17e7f9edfd9cc054e5e77))
* **held:** compiler memory rule (D8): budget a quarter of RAM, close above 1.5x settled size ([#4903](https://github.com/carrick-tools/carrick/issues/4903)) ([81ce7ce](https://github.com/carrick-tools/carrick/commit/81ce7ce23ad8307cf34aa606ba6bd446810cb87b))
* **held:** count a GraphQL row kept silent only by the declared fill as not checked ([#4940](https://github.com/carrick-tools/carrick/issues/4940) S1, S2) ([#4955](https://github.com/carrick-tools/carrick/issues/4955)) ([372b156](https://github.com/carrick-tools/carrick/commit/372b156fc4d438ff14e22c2945fe0f6d3ca323df))
* **held:** find_site places a value by its parent slot, not its old text ([#4556](https://github.com/carrick-tools/carrick/issues/4556)) ([#4558](https://github.com/carrick-tools/carrick/issues/4558)) ([fc37ebf](https://github.com/carrick-tools/carrick/commit/fc37ebf07aab3a114fdd8a6c458f9ae4abd30f68))
* **held:** index commit not fetched is said plainly and re-tried without a restart ([#5276](https://github.com/carrick-tools/carrick/issues/5276)) ([ad563df](https://github.com/carrick-tools/carrick/commit/ad563df07889add9340fdb61628228f3fe458d6d))
* **held:** look up the cause of a break for every edit ask ([#5282](https://github.com/carrick-tools/carrick/issues/5282)) ([ca23912](https://github.com/carrick-tools/carrick/commit/ca23912ce2fceb37b40b900d0882c2db0c73180b))
* **held:** no held ask is lost while the daemon is busy ([#5119](https://github.com/carrick-tools/carrick/issues/5119)) ([267ba69](https://github.com/carrick-tools/carrick/commit/267ba6982b4087dba0ac3a643125be7a4039ae94))
* **held:** start the engine on the next turn so the cold answer returns first ([#5014](https://github.com/carrick-tools/carrick/issues/5014)) ([#5015](https://github.com/carrick-tools/carrick/issues/5015)) ([113e57b](https://github.com/carrick-tools/carrick/commit/113e57b8ac7bec7356e0b3a714c0dc87c657d549))
* **held:** the daemon and detached hook children never keep the hook's directory ([#5123](https://github.com/carrick-tools/carrick/issues/5123)) ([991c120](https://github.com/carrick-tools/carrick/commit/991c1206e05365fe3c7474a3fb3dacda9e9d2f8c))
* **held:** the first gate of a main-checkout engine started by an edit reads the index commit's text ([#5052](https://github.com/carrick-tools/carrick/issues/5052)) ([#5233](https://github.com/carrick-tools/carrick/issues/5233)) ([5a54921](https://github.com/carrick-tools/carrick/commit/5a549219b4ffd4a3df7805de4948c4b740d363c1))
* **held:** use a held pull only when it answers the text just sent ([#4890](https://github.com/carrick-tools/carrick/issues/4890)) ([8c3b04e](https://github.com/carrick-tools/carrick/commit/8c3b04e2ffb96c06142374bfe65b836ca5599b5a)), closes [#4884](https://github.com/carrick-tools/carrick/issues/4884)
* **held:** worktree dependency guard ignores main's untracked build output ([#5038](https://github.com/carrick-tools/carrick/issues/5038)) ([#5122](https://github.com/carrick-tools/carrick/issues/5122)) ([4ef3695](https://github.com/carrick-tools/carrick/commit/4ef3695753318b84ee0a19f22c0a2b9e0c23a61f))
* **hook:** a counterpart edited in the session's own worktree holds the stale-copy break ([#5124](https://github.com/carrick-tools/carrick/issues/5124)) ([b0a0518](https://github.com/carrick-tools/carrick/commit/b0a05181d9d2f0c0b20537dda029e872ddeb52ed))
* **hook:** a full re-check that ran nothing never retracts an early break ([#4678](https://github.com/carrick-tools/carrick/issues/4678)) ([607037c](https://github.com/carrick-tools/carrick/commit/607037c9411558251f89bdab6a26692d6e966e2a))
* **hook:** no service re-read or whole-change check from a linked worktree ([#5038](https://github.com/carrick-tools/carrick/issues/5038) T4) ([#5118](https://github.com/carrick-tools/carrick/issues/5118)) ([0c3339c](https://github.com/carrick-tools/carrick/commit/0c3339c01ccd354e170c16c1a77a2363da9112f8))
* **hook:** one hook result never exceeds what the harness passes whole ([#5183](https://github.com/carrick-tools/carrick/issues/5183)) ([199fdee](https://github.com/carrick-tools/carrick/commit/199fdee02879b7cef87bc0cc628c5665cc352f3b))
* **hook:** reuse block speaks only for a function the edit added ([#5125](https://github.com/carrick-tools/carrick/issues/5125)) ([323f06f](https://github.com/carrick-tools/carrick/commit/323f06f6964738806ede315e066fc821080b9c80))
* **hooks:** a change to both sides of a contract is judged by the whole-change check, not against a stale copy ([#5107](https://github.com/carrick-tools/carrick/issues/5107)) ([3e4b522](https://github.com/carrick-tools/carrick/commit/3e4b5225b3b4dc467747509860fe54cffe812684))
* **hooks:** a sub-agent's edit takes the fact-file path like the main session's ([#4615](https://github.com/carrick-tools/carrick/issues/4615)) ([#4615](https://github.com/carrick-tools/carrick/issues/4615)) ([722f065](https://github.com/carrick-tools/carrick/commit/722f06523963659516f02b862db36dab30a16121))
* **hooks:** agent hooks find Carrick after a Node switch ([#4762](https://github.com/carrick-tools/carrick/issues/4762)) ([76581ff](https://github.com/carrick-tools/carrick/commit/76581ffd1b89c1389e18777968d3875464a3ac8a))
* **hook:** say fact lines again after a context compaction ([#5175](https://github.com/carrick-tools/carrick/issues/5175)) ([0800035](https://github.com/carrick-tools/carrick/commit/080003575392aa8d332d1b2d3970cb2d681862b3))
* **hook:** say the same-name line only when the similar answer judges the same job ([#5368](https://github.com/carrick-tools/carrick/issues/5368)) ([5fff084](https://github.com/carrick-tools/carrick/commit/5fff084e781bc37e04f5ebfdfbf24d72c3f058b8))
* **hook:** say when a folder's fact lines are off or partial ([#5184](https://github.com/carrick-tools/carrick/issues/5184)) ([ccb4f6c](https://github.com/carrick-tools/carrick/commit/ccb4f6c5e0dc643e1523e5ecc46368390bc6cd94))
* **hooks:** fact lines for a file in a subfolder on Windows ([#5219](https://github.com/carrick-tools/carrick/issues/5219)) ([6438d0b](https://github.com/carrick-tools/carrick/commit/6438d0bb0db2a66f18836391bfb99f6c46fe03f4))
* **hooks:** match Devin tool names so its edits, reads and commands get answers ([#5257](https://github.com/carrick-tools/carrick/issues/5257)) ([a1b878a](https://github.com/carrick-tools/carrick/commit/a1b878ab646aa8e13df56e1c4345105fe2f38635))
* **hooks:** print the similar-function block in a fact-file edit's own result ([#4633](https://github.com/carrick-tools/carrick/issues/4633)) ([1c6accd](https://github.com/carrick-tools/carrick/commit/1c6accde7d5d18ae70380b17e90d85112c86ddbf)), closes [#4632](https://github.com/carrick-tools/carrick/issues/4632)
* **hooks:** Stop says nothing when a change was not fully checked ([#5093](https://github.com/carrick-tools/carrick/issues/5093)) ([daba867](https://github.com/carrick-tools/carrick/commit/daba86714493b166495c7cd3f67bf60050d5529d))
* **hooks:** the clean line names the files edited, not operations "changed" ([#5106](https://github.com/carrick-tools/carrick/issues/5106)) ([9df56c1](https://github.com/carrick-tools/carrick/commit/9df56c130caab16a9297083fca6c7d3b1697face))
* **hook:** Stop counts a stated early break once and never contradicts it ([#4904](https://github.com/carrick-tools/carrick/issues/4904)) ([d072186](https://github.com/carrick-tools/carrick/commit/d072186a549b88de9e34c699c72b7850c7024d4d))
* **hook:** the Bash hook writes a post-bash timing row through timed ([#4415](https://github.com/carrick-tools/carrick/issues/4415)) ([#4435](https://github.com/carrick-tools/carrick/issues/4435)) ([3ddaa91](https://github.com/carrick-tools/carrick/commit/3ddaa917eef527fda96ff7dc33270f60ea09bb85))
* **init:** a change in the index's counts alone never rewrites the rules section ([#4999](https://github.com/carrick-tools/carrick/issues/4999)) ([344d211](https://github.com/carrick-tools/carrick/commit/344d211a5a45cd078b9021aa600aab1f19831e66))
* **init:** a second init re-reads the index when its project moved, and the fact file follows the project ([#5098](https://github.com/carrick-tools/carrick/issues/5098)) ([5e38bda](https://github.com/carrick-tools/carrick/commit/5e38bdaf89b503106ec5e566e9e0970978a8f1f8))
* **init:** help text no longer says four task skills (five ship) ([#5169](https://github.com/carrick-tools/carrick/issues/5169)) ([dd0e957](https://github.com/carrick-tools/carrick/commit/dd0e95778c0734bb46a6843fb8cf5618f35cf2b0))
* **init:** hooks in settings.local.json run from a subfolder or linked worktree ([#5245](https://github.com/carrick-tools/carrick/issues/5245)) ([cbbeebd](https://github.com/carrick-tools/carrick/commit/cbbeebd4a0d318214b18f4909787091da73aea7a)), closes [#5035](https://github.com/carrick-tools/carrick/issues/5035)
* **init:** init updates the Carrick files a team committed, so the commit it asks for exists ([#4979](https://github.com/carrick-tools/carrick/issues/4979)) ([5f72b63](https://github.com/carrick-tools/carrick/commit/5f72b63f19bbad39d47c6aa3c4d7ab8ceeb50346))
* **init:** refuse below the git root instead of setting up the folder as its own project ([#5261](https://github.com/carrick-tools/carrick/issues/5261)) ([0a18a54](https://github.com/carrick-tools/carrick/commit/0a18a54d0f4ed3429c4df6303ea4b667bf04bff3)), closes [#5035](https://github.com/carrick-tools/carrick/issues/5035)
* **init:** rule 5 tells the agent each edit is checked in the background ([#5079](https://github.com/carrick-tools/carrick/issues/5079)) ([9722dab](https://github.com/carrick-tools/carrick/commit/9722dab6e0233ecc0cb431f7665cd2d6681684a6)), closes [#5076](https://github.com/carrick-tools/carrick/issues/5076)
* **init:** say less at setup ([#5092](https://github.com/carrick-tools/carrick/issues/5092)) ([a5049dd](https://github.com/carrick-tools/carrick/commit/a5049ddc01957720b9c0c6c88c5739db149aa522))
* **init:** the exclude block keeps a running check's temporary files out of git status ([#4983](https://github.com/carrick-tools/carrick/issues/4983)) ([f85acde](https://github.com/carrick-tools/carrick/commit/f85acde9f3d0e7354cfa9b7aacb809fb8e44a9b5))
* **install:** a Deno repo with no lockfile still gets its dependencies ([#5097](https://github.com/carrick-tools/carrick/issues/5097)) ([c30de5d](https://github.com/carrick-tools/carrick/commit/c30de5dfac0d6ae26b3863a39236e9e4bae7ca39))
* **intents:** reuse a previous sentence only for the same function ([#5067](https://github.com/carrick-tools/carrick/issues/5067)) ([9ba3048](https://github.com/carrick-tools/carrick/commit/9ba30484ddb6fadeee0432cc328c498940e41611))
* **judge:** a field the served GraphQL schema declares and the record lacks reads unverifiable ([#4669](https://github.com/carrick-tools/carrick/issues/4669)) ([866a7e2](https://github.com/carrick-tools/carrick/commit/866a7e2e1d82c5ed5ff6bb9ec0da6bad4cd14e47))
* let Deno fetch modules from non-default hosts in install and type capture ([#5303](https://github.com/carrick-tools/carrick/issues/5303)) ([046b4d4](https://github.com/carrick-tools/carrick/commit/046b4d477c59e6f53a4c297d9ef5ec74c73de44b))
* **library:** save a decorated method no claim reads as no_op_claim ([#4821](https://github.com/carrick-tools/carrick/issues/4821)) ([c5cb722](https://github.com/carrick-tools/carrick/commit/c5cb722c3a137c80084133ffd3d48ccdda021dc3))
* **local-mode:** a re-check marks a verdict against a changed service in another repository ([#4837](https://github.com/carrick-tools/carrick/issues/4837)) ([731d4e5](https://github.com/carrick-tools/carrick/commit/731d4e5973ec258b5cbb58fbd53a6080f4add3a7)), closes [#4819](https://github.com/carrick-tools/carrick/issues/4819)
* **local-mode:** carrick refresh reads the hosted index only and the hook starts no scan ([#5326](https://github.com/carrick-tools/carrick/issues/5326)) ([a03d413](https://github.com/carrick-tools/carrick/commit/a03d413e195a2b5020750da6720bc802030d0afb))
* **local-mode:** the edit hook states only what the re-check's judge stated ([#4716](https://github.com/carrick-tools/carrick/issues/4716)) ([c13c271](https://github.com/carrick-tools/carrick/commit/c13c2713a7465ce9e1083be4ec0227d07ab30617))
* **local-mode:** the re-check lists each operation once ([#4714](https://github.com/carrick-tools/carrick/issues/4714)) ([5bbecb3](https://github.com/carrick-tools/carrick/commit/5bbecb397b378bb9e73c65799e3c275b13bb8233))
* **local-mode:** withhold line numbers about files that differ from the index ([#4842](https://github.com/carrick-tools/carrick/issues/4842)) ([f148401](https://github.com/carrick-tools/carrick/commit/f14840139378339fb34343998ea9962a9eaa9e27))
* **local:** a re-scan with no compiler engine says the check did not run ([#4875](https://github.com/carrick-tools/carrick/issues/4875)) ([9de530b](https://github.com/carrick-tools/carrick/commit/9de530ba1cee9f474b4fbfb93d324cb677a42678))
* **local:** a rescan at the held commit replaces the local copy ([#4853](https://github.com/carrick-tools/carrick/issues/4853)) ([37e49e2](https://github.com/carrick-tools/carrick/commit/37e49e2eddbb34aafabf49ee92b564278931cf80))
* **local:** each repo's hosted copy moves on its own ([#4838](https://github.com/carrick-tools/carrick/issues/4838)) ([f1d2e72](https://github.com/carrick-tools/carrick/commit/f1d2e72d1523e2ebd079abe50cde0969edb162f5))
* **local:** say it when a repo's local copy is kept back, in one sentence (T2) ([#4845](https://github.com/carrick-tools/carrick/issues/4845)) ([957ca7e](https://github.com/carrick-tools/carrick/commit/957ca7eae585dacd3ecef35e8a3c49090df77bd4))
* **lsp:** counterpart paths in the client's spelling; lens and definition span the line ([#5223](https://github.com/carrick-tools/carrick/issues/5223)) ([a9a1b82](https://github.com/carrick-tools/carrick/commit/a9a1b820d117b46663d56150b97579c48a86d221))
* **lsp:** the status bar names the workspace's services ([#911](https://github.com/carrick-tools/carrick/issues/911)) ([#5231](https://github.com/carrick-tools/carrick/issues/5231)) ([bbed4c9](https://github.com/carrick-tools/carrick/commit/bbed4c9b6e3525cb3ff035d273d8926ad424e695))
* **manifest:** a queue send with no stated scope types its payload at its request slot (T6b) ([#4625](https://github.com/carrick-tools/carrick/issues/4625)) ([f8becbc](https://github.com/carrick-tools/carrick/commit/f8becbca0a2ec76caf7a6be3f200121f265c3868))
* **manifest:** every socket emit site gets its own type entry and verdict ([#4780](https://github.com/carrick-tools/carrick/issues/4780)) ([1250d11](https://github.com/carrick-tools/carrick/commit/1250d11de3390a933967928637b4b8957999e535)), closes [#4779](https://github.com/carrick-tools/carrick/issues/4779)
* **match:** a same-name row is moved first only if it is in the score top six ([#4548](https://github.com/carrick-tools/carrick/issues/4548)) ([e54fcee](https://github.com/carrick-tools/carrick/commit/e54fcee9a022567b7573a13da20b93cfd1b5aa6a))
* **matched-pass:** own the deadline, stop the running service at the ceiling ([#5350](https://github.com/carrick-tools/carrick/issues/5350)) ([13a1556](https://github.com/carrick-tools/carrick/commit/13a15568c209bb513565623b1be8d98fc814556f))
* **npm:** a service with no rows asks for no engine admission and leaves no note ([#5008](https://github.com/carrick-tools/carrick/issues/5008)) ([#5009](https://github.com/carrick-tools/carrick/issues/5009)) ([1575896](https://github.com/carrick-tools/carrick/commit/1575896a5f403d760d3b2e4cd96d4fe91a96dbd6))
* **npm:** depend on @ts-morph/common with ts-morph's own range so yarn installs one copy ([#4719](https://github.com/carrick-tools/carrick/issues/4719)) ([#4722](https://github.com/carrick-tools/carrick/issues/4722)) ([30a952c](https://github.com/carrick-tools/carrick/commit/30a952c9527c7782e358216be8acd3cc4e3f0cf4))
* **npm:** editor rows name the dispatch case and drop the raw result code ([#5248](https://github.com/carrick-tools/carrick/issues/5248)) ([#5270](https://github.com/carrick-tools/carrick/issues/5270)) ([483444e](https://github.com/carrick-tools/carrick/commit/483444eef21d39edaac7a0a031d970ed1c1744cb))
* **npm:** go-to-definition gives no location when the counterpart line is unknown ([#5260](https://github.com/carrick-tools/carrick/issues/5260)) ([84dbded](https://github.com/carrick-tools/carrick/commit/84dbded31ff0c11be3ed99f1cc64304911076ea3))
* **npm:** never end a busy daemon of this build for a late hello ([#4991](https://github.com/carrick-tools/carrick/issues/4991)) ([#5006](https://github.com/carrick-tools/carrick/issues/5006)) ([a651f4e](https://github.com/carrick-tools/carrick/commit/a651f4eb2d0fcc9ba4b2ef4abb1e722773281b87))
* **npm:** the hook's root is the one .carrick folder a check reads (carrick[#1534](https://github.com/carrick-tools/carrick/issues/1534)) ([#4593](https://github.com/carrick-tools/carrick/issues/4593)) ([af07dd7](https://github.com/carrick-tools/carrick/commit/af07dd7db525da343a8d0991a0972c5fa0667935))
* **npm:** the platform package builder's addon is optional in its types ([#5452](https://github.com/carrick-tools/carrick/issues/5452)) ([5216081](https://github.com/carrick-tools/carrick/commit/5216081be744e512cb6af10a5ab20718c94abe7f))
* **pr-check:** a removal main's own commits placed is main's (F1 T3, [#5393](https://github.com/carrick-tools/carrick/issues/5393)) ([#5396](https://github.com/carrick-tools/carrick/issues/5396)) ([a9e2d26](https://github.com/carrick-tools/carrick/commit/a9e2d266dcbbc6c2ba6f566fb9ef271522851db6))
* **pr-check:** carry a service the PR leaves alone when only main changed it (F1-T2) ([#5407](https://github.com/carrick-tools/carrick/issues/5407)) ([a60d170](https://github.com/carrick-tools/carrick/commit/a60d17063857ff37fef4897c65ab06ce5781a222))
* **pr-check:** judge main's index per service when main moved since it (F1-T1) ([#5397](https://github.com/carrick-tools/carrick/issues/5397)) ([dfa77e7](https://github.com/carrick-tools/carrick/commit/dfa77e7f3e0f5d6bd7b2fb570ab8bfe6d8900cea))
* **pr-check:** replay main's setup when the PR leaves the manifests alone (E4) ([#5412](https://github.com/carrick-tools/carrick/issues/5412)) ([805a548](https://github.com/carrick-tools/carrick/commit/805a5488cccee632a018c31c421c26e9b5972737))
* **pr:** a removed HTTP route or procedure served by an unread registration the PR wrote is a candidate break row ([#3225](https://github.com/carrick-tools/carrick/issues/3225)) ([#4801](https://github.com/carrick-tools/carrick/issues/4801)) ([8bc98c9](https://github.com/carrick-tools/carrick/commit/8bc98c93f1a8c2b13773b0c1ad017b47a9a33fca))
* **pr:** a removed socket or pub/sub row served by an unread registration the PR wrote is a candidate ([#4756](https://github.com/carrick-tools/carrick/issues/4756)) ([aa8af6b](https://github.com/carrick-tools/carrick/commit/aa8af6bdb50e23a22e3b8505fcd16c78ed2eb827))
* **reach:** a changed schema file no longer makes the type reach whole ([#5404](https://github.com/carrick-tools/carrick/issues/5404)) ([d013c41](https://github.com/carrick-tools/carrick/commit/d013c4182150afa71b79e0d2933df641e1a5fc82))
* **read-place:** a listener or subscriber entry stores the position of its message parameter ([#4751](https://github.com/carrick-tools/carrick/issues/4751)) ([d228d14](https://github.com/carrick-tools/carrick/commit/d228d1418c28e9bb9eb6c750d11291b03a99148d)), closes [#4677](https://github.com/carrick-tools/carrick/issues/4677)
* **recheck:** a socket or pub/sub mismatch states the sender's type as sent and the listener's as expected ([#4772](https://github.com/carrick-tools/carrick/issues/4772)) ([5e92394](https://github.com/carrick-tools/carrick/commit/5e923942397b30c7e13fc1ba1eb53a26d50f1b95))
* **recheck:** keep the walks of carried services the re-check's scan also writes ([#4620](https://github.com/carrick-tools/carrick/issues/4620)) ([c5a9f0d](https://github.com/carrick-tools/carrick/commit/c5a9f0d61ec2622de01f6baa4862113d096086fb))
* **recheck:** verdict against a changed, un-reread service says so ([#4773](https://github.com/carrick-tools/carrick/issues/4773)) ([#4818](https://github.com/carrick-tools/carrick/issues/4818)) ([7e43b6d](https://github.com/carrick-tools/carrick/commit/7e43b6d68c7ace9b6c5b7024bf9a4540c151bf6b))
* **repo:** untrack src/sidecar/node_modules and fail CI when one is tracked outside fixtures ([#5165](https://github.com/carrick-tools/carrick/issues/5165)) ([b587726](https://github.com/carrick-tools/carrick/commit/b587726b44289672a0ba684fa6edd91039fa87d3))
* **request_summary:** a function handed to a runner is named only by the call that handed it ([#5302](https://github.com/carrick-tools/carrick/issues/5302)) ([b37af43](https://github.com/carrick-tools/carrick/commit/b37af439ef4de6c1495c3388617a35bba85c8270))
* **request_summary:** a name slot over a lost walk says walk_lost ([#4452](https://github.com/carrick-tools/carrick/issues/4452)) ([#4488](https://github.com/carrick-tools/carrick/issues/4488)) ([53dc916](https://github.com/carrick-tools/carrick/commit/53dc916b1831632b46d85353768e133a05b3d9c4))
* **request_summary:** one answerer for a body function's value ([#4613](https://github.com/carrick-tools/carrick/issues/4613)) ([d33763a](https://github.com/carrick-tools/carrick/commit/d33763af3514a94e418b22a4586622757e2d2add))
* **request-summary:** a base-path row at a line its callers state goes (carrick[#4531](https://github.com/carrick-tools/carrick/issues/4531)) ([#4589](https://github.com/carrick-tools/carrick/issues/4589)) ([bf7d5bf](https://github.com/carrick-tools/carrick/commit/bf7d5bf867d31358d2913a89d12bc4c0f6328630))
* **request-summary:** a maker-bound name decided in a sibling file is read there ([#4471](https://github.com/carrick-tools/carrick/issues/4471)) ([07fb340](https://github.com/carrick-tools/carrick/commit/07fb34047e58661ca4625f4735cc141b9464199a))
* **request-summary:** a two-row caller states its own request (carrick[#4532](https://github.com/carrick-tools/carrick/issues/4532)) ([#4606](https://github.com/carrick-tools/carrick/issues/4606)) ([9fd01e1](https://github.com/carrick-tools/carrick/commit/9fd01e14a43523dcad2ddade1f30cf0accfb0ec0))
* **request-summary:** each spelling of a package asks its own maker (carrick[#4562](https://github.com/carrick-tools/carrick/issues/4562)) ([#4575](https://github.com/carrick-tools/carrick/issues/4575)) ([65a5fa7](https://github.com/carrick-tools/carrick/commit/65a5fa71b4b63a6a4f993c7c6bef9704ed140f26))
* **request-summary:** pooled maker values at two calls state the resolver's reason ([#4450](https://github.com/carrick-tools/carrick/issues/4450)) ([e4ffe0c](https://github.com/carrick-tools/carrick/commit/e4ffe0c022c635591a653fd07d9f354e1cff5982))
* **request-summary:** the declaration ask covers the siblings' members (carrick[#4445](https://github.com/carrick-tools/carrick/issues/4445) T1) ([#4481](https://github.com/carrick-tools/carrick/issues/4481)) ([3c7e45e](https://github.com/carrick-tools/carrick/commit/3c7e45e91c812ca177ab49cea0f149ac5aacfcc0))
* **scan:** a dependency-only manifest change keeps per-service reach beside a schema file or a scripts edit (E3, [#3115](https://github.com/carrick-tools/carrick/issues/3115)) ([#5411](https://github.com/carrick-tools/carrick/issues/5411)) ([9c9491f](https://github.com/carrick-tools/carrick/commit/9c9491fa0cca01edc471538d9397786c669f3c77))
* **scan:** name the file a slow discovery step is on, at info ([#3766](https://github.com/carrick-tools/carrick/issues/3766)) ([#4812](https://github.com/carrick-tools/carrick/issues/4812)) ([7cc23bc](https://github.com/carrick-tools/carrick/commit/7cc23bc8e361282d3585d8c1b0166c675c9491fc))
* **scanner:** a --no-upload run that writes a question queue leaves its scan row open ([#5529](https://github.com/carrick-tools/carrick/issues/5529)) ([64fe2e8](https://github.com/carrick-tools/carrick/commit/64fe2e8213411d7344728bf34394469a3b1c9457))
* **scanner:** a body written in a helper's request options is the call's request ([#5495](https://github.com/carrick-tools/carrick/issues/5495)) ([#5502](https://github.com/carrick-tools/carrick/issues/5502)) ([2ca476b](https://github.com/carrick-tools/carrick/commit/2ca476bf4f476b4fb430e52ba7edb198be85034b))
* **scanner:** a call through a computed key on a library receiver is saved with its key's reason ([#4327](https://github.com/carrick-tools/carrick/issues/4327) T0) ([#4363](https://github.com/carrick-tools/carrick/issues/4363)) ([0bdc84d](https://github.com/carrick-tools/carrick/commit/0bdc84d8365d69d51f96a7ceb9a5fe44d73f3c4d))
* **scanner:** a file route built by a helper call reads its handler at the callback ([#5501](https://github.com/carrick-tools/carrick/issues/5501)) ([1a6d49c](https://github.com/carrick-tools/carrick/commit/1a6d49c16c8678ce5fd6efdeb86d7014f7966ea0))
* **scanner:** a guard in a loop body drops the element it skips ([#4265](https://github.com/carrick-tools/carrick/issues/4265)) ([#4322](https://github.com/carrick-tools/carrick/issues/4322)) ([6d7b836](https://github.com/carrick-tools/carrick/commit/6d7b836b09599f05a38374f131a9fd8b54719105))
* **scanner:** a lead whose name is unread says why ([#4500](https://github.com/carrick-tools/carrick/issues/4500)) ([#4550](https://github.com/carrick-tools/carrick/issues/4550)) ([250738c](https://github.com/carrick-tools/carrick/commit/250738c6277439b27e9492e4a38ae84e050c95d4))
* **scanner:** a lost walk's sites say walk_lost ([#4437](https://github.com/carrick-tools/carrick/issues/4437)) ([bb73df9](https://github.com/carrick-tools/carrick/commit/bb73df9bb73151e64b16376868d314a3ec230114))
* **scanner:** a maker-decided site reads its response at the labelled call ([#4319](https://github.com/carrick-tools/carrick/issues/4319) T1) ([#4384](https://github.com/carrick-tools/carrick/issues/4384)) ([237a051](https://github.com/carrick-tools/carrick/commit/237a0518ce42a03ac37ee0a7b49923bee7058502))
* **scanner:** a send a sibling makes on a maker's value is saved as missed_inside ([#4445](https://github.com/carrick-tools/carrick/issues/4445) T2) ([#4476](https://github.com/carrick-tools/carrick/issues/4476)) ([a5a9c9a](https://github.com/carrick-tools/carrick/commit/a5a9c9a223e2398f614c4cfe19222f4d925e5da2))
* **scanner:** a summary row of a labelled send states the label's method ([#4373](https://github.com/carrick-tools/carrick/issues/4373) T1) ([#4408](https://github.com/carrick-tools/carrick/issues/4408)) ([7c4b817](https://github.com/carrick-tools/carrick/commit/7c4b817546afdfb7ab03e588f8dc27de95d349c2))
* **scanner:** an unfollowable import that names only a package contests no exported object ([#4831](https://github.com/carrick-tools/carrick/issues/4831)) ([fbe5cf2](https://github.com/carrick-tools/carrick/commit/fbe5cf2bd46a46bd2a6619defa22b462bc273f2f))
* **scanner:** an unread procedure site makes its removed rows candidates ([#4554](https://github.com/carrick-tools/carrick/issues/4554)) ([0500517](https://github.com/carrick-tools/carrick/commit/0500517acae94f853b45db26bfbe5602a17fa53e))
* **scanner:** ask a hand-back caller only where its wrapper holds the transport ([#4270](https://github.com/carrick-tools/carrick/issues/4270)) ([#4301](https://github.com/carrick-tools/carrick/issues/4301)) ([d171470](https://github.com/carrick-tools/carrick/commit/d171470d7e465c9e0ac7541fdd40db53a2484f87))
* **scanner:** key an import's uses by its binding, not its name ([#4590](https://github.com/carrick-tools/carrick/issues/4590)) ([#4832](https://github.com/carrick-tools/carrick/issues/4832)) ([54c388d](https://github.com/carrick-tools/carrick/commit/54c388d97be20ca11c74869f4e566c5524a1a39e))
* **scanner:** read a conditional query tail as a query ([#5563](https://github.com/carrick-tools/carrick/issues/5563)) ([#5582](https://github.com/carrick-tools/carrick/issues/5582)) ([060faa8](https://github.com/carrick-tools/carrick/commit/060faa806a2ff99e441523f6491b3de3fb6b9fca))
* **scanner:** the held-open fold step says why it keeps a request line ([#4374](https://github.com/carrick-tools/carrick/issues/4374)) ([#4533](https://github.com/carrick-tools/carrick/issues/4533)) ([bc39ccf](https://github.com/carrick-tools/carrick/commit/bc39ccf1a3a8485be7356022891f2e11fd4ff1bf))
* **scanner:** the model row at a maker site's labelled call goes ([#4319](https://github.com/carrick-tools/carrick/issues/4319) T2) ([#4505](https://github.com/carrick-tools/carrick/issues/4505)) ([71cd8b4](https://github.com/carrick-tools/carrick/commit/71cd8b4939ec2a69ebb810c50d6a05d582cfb8ec))
* **scope:** a changed schema file re-analyses only the services that read it ([#5424](https://github.com/carrick-tools/carrick/issues/5424)) ([af621dd](https://github.com/carrick-tools/carrick/commit/af621dd7a6a5c00d5588bed2d059adc0f9afac57))
* **scope:** name the refusing rule in the unread dependency move line ([#5471](https://github.com/carrick-tools/carrick/issues/5471)) ([5161ab9](https://github.com/carrick-tools/carrick/commit/5161ab970ed203a82bba939ac48421aaf271689c))
* **sidecar:** a consumer call result that is a bare type parameter or a generic library class states no type ([#4513](https://github.com/carrick-tools/carrick/issues/4513) P1) ([#4791](https://github.com/carrick-tools/carrick/issues/4791)) ([a5eae5e](https://github.com/carrick-tools/carrick/commit/a5eae5eaec741f6cf2282be142de6efca185508c))
* **sidecar:** a declared handler with no success reply body decides no_success_payload (T2a) ([#4795](https://github.com/carrick-tools/carrick/issues/4795)) ([74d38b4](https://github.com/carrick-tools/carrick/commit/74d38b4a6b24606f89b0715b6b49f53e22ce96f7))
* **sidecar:** a GraphQL leaf is compared and stored in its scalar's sent type ([#4403](https://github.com/carrick-tools/carrick/issues/4403) T-B2) ([#4459](https://github.com/carrick-tools/carrick/issues/4459)) ([ac525a9](https://github.com/carrick-tools/carrick/commit/ac525a9824e5115bed0f5b94ec4b9c058d9a1777))
* **sidecar:** a member read follows its declaration, and a cut value trace is never declared at a member ([#5557](https://github.com/carrick-tools/carrick/issues/5557)) ([#5594](https://github.com/carrick-tools/carrick/issues/5594)) ([a7973e5](https://github.com/carrick-tools/carrick/commit/a7973e51b7f9443d4510431ceb2fde574f6d9d37))
* **sidecar:** a model-found place reads a built schema, a declaration, and another package's file ([#5542](https://github.com/carrick-tools/carrick/issues/5542)) ([444d85b](https://github.com/carrick-tools/carrick/commit/444d85b7e37a7525c1903985d31c9dfd561349d2))
* **sidecar:** a request read never takes an unrelated cast or a line's first expression ([#4709](https://github.com/carrick-tools/carrick/issues/4709)) ([#4711](https://github.com/carrick-tools/carrick/issues/4711)) ([51c4540](https://github.com/carrick-tools/carrick/commit/51c454066567e5d3ed1062918b97e9f6d7ef7efc))
* **sidecar:** a request read off the reply object answers reply_state ([#4700](https://github.com/carrick-tools/carrick/issues/4700)) ([746e390](https://github.com/carrick-tools/carrick/commit/746e3906c4d6f6e188bd937949a9319875926e70))
* **sidecar:** a request schema place reads the schema's input; a missing function counts occurrences over the file ([#5545](https://github.com/carrick-tools/carrick/issues/5545)) ([32af289](https://github.com/carrick-tools/carrick/commit/32af289e31df3b69a08963fbf9aea915465063ab))
* **sidecar:** a root GraphQL scalar the server's serializer rejects is not read as compatible ([#4940](https://github.com/carrick-tools/carrick/issues/4940) B1) ([#4954](https://github.com/carrick-tools/carrick/issues/4954)) ([05bc32e](https://github.com/carrick-tools/carrick/commit/05bc32eeb692153f8a2bcd947abe580e0facb70a))
* **sidecar:** a service under a hoisted root install is not a bare checkout ([#4820](https://github.com/carrick-tools/carrick/issues/4820)) ([ff25b23](https://github.com/carrick-tools/carrick/commit/ff25b23429b5fb01191a6dcf4ad7f182867ea178))
* **sidecar:** a status read off an Error object is an error status ([#5511](https://github.com/carrick-tools/carrick/issues/5511)) ([#5514](https://github.com/carrick-tools/carrick/issues/5514)) ([e69971b](https://github.com/carrick-tools/carrick/commit/e69971bb538c28cd7e546de1e63196a32fe04100))
* **sidecar:** a text or line anchor outside the row's own handler gives unknown (T2) ([#4727](https://github.com/carrick-tools/carrick/issues/4727)) ([6ebcd44](https://github.com/carrick-tools/carrick/commit/6ebcd448a9c0084d4e48d535cabc875a8444b6a8))
* **sidecar:** an any left by an unresolved import never reads as declared ([#5557](https://github.com/carrick-tools/carrick/issues/5557)) ([#5570](https://github.com/carrick-tools/carrick/issues/5570)) ([868afa7](https://github.com/carrick-tools/carrick/commit/868afa701ddffea089d2db5d741d1c927284989d))
* **sidecar:** an open wrapper generic is not replaced by the next argument ([#4689](https://github.com/carrick-tools/carrick/issues/4689)) ([#4699](https://github.com/carrick-tools/carrick/issues/4699)) ([7354f2d](https://github.com/carrick-tools/carrick/commit/7354f2d5e97df67a0cdeab2b35d0bc6174945052))
* **sidecar:** an unread serialised-body handler keeps the sends it found ([#5139](https://github.com/carrick-tools/carrick/issues/5139)) ([8e36961](https://github.com/carrick-tools/carrick/commit/8e36961e0ed9d820e990fe1d60721d00c59b9348)), closes [#5133](https://github.com/carrick-tools/carrick/issues/5133)
* **sidecar:** compare GraphQL fields the root record lacks or converts in the type the served schema declares ([#4732](https://github.com/carrick-tools/carrick/issues/4732)) ([229e25e](https://github.com/carrick-tools/carrick/commit/229e25e455d088e2aa8350223052edfacbc85bbb))
* **sidecar:** compiler engine reads an unbuilt bundled workspace package from its source ([#5554](https://github.com/carrick-tools/carrick/issues/5554)) ([#5562](https://github.com/carrick-tools/carrick/issues/5562)) ([753fc65](https://github.com/carrick-tools/carrick/commit/753fc65e618c555038738e7a46859d204d3c9bbf))
* **sidecar:** compiler engine reads Promise subclasses, event-map entries and unwrapped result wrappers as their payload ([#5524](https://github.com/carrick-tools/carrick/issues/5524)) ([6e2935f](https://github.com/carrick-tools/carrick/commit/6e2935f6adb51282d56667f5edce943f67923357))
* **sidecar:** give each Deno project read its own graph root and replace shared cache files whole ([#5447](https://github.com/carrick-tools/carrick/issues/5447)) ([ff1129d](https://github.com/carrick-tools/carrick/commit/ff1129d6d1b79264bc164db1a98843ae48e433c3))
* **sidecar:** GraphQL producer responses are compared and stored in wire form ([#4275](https://github.com/carrick-tools/carrick/issues/4275) T1) ([#4399](https://github.com/carrick-tools/carrick/issues/4399)) ([e4410da](https://github.com/carrick-tools/carrick/commit/e4410da81fbbd6db5bee53d0d1030cb224530345))
* **sidecar:** held request rules apply below the top level; a zod 4 catch reads silent ([#5291](https://github.com/carrick-tools/carrick/issues/5291)) ([ba2068f](https://github.com/carrick-tools/carrick/commit/ba2068f0ad9b1fc44220597bf93f45aa0e6dbdb8)), closes [#5284](https://github.com/carrick-tools/carrick/issues/5284)
* **sidecar:** keep ambient-module imports and drop types names in the shadow ([#5431](https://github.com/carrick-tools/carrick/issues/5431)) ([#5435](https://github.com/carrick-tools/carrick/issues/5435)) ([459a2f8](https://github.com/carrick-tools/carrick/commit/459a2f8e691ea13d6675f73225dae15741340a3a))
* **sidecar:** read a client method's result as the body it parsed, without members its callback adds ([#5515](https://github.com/carrick-tools/carrick/issues/5515)) ([41a6406](https://github.com/carrick-tools/carrick/commit/41a64069f9877dc139f99c7bdbd2c817e5be6605))
* **sidecar:** read a kept or returned client promise as the body it parsed ([#5518](https://github.com/carrick-tools/carrick/issues/5518)) ([66ad6f6](https://github.com/carrick-tools/carrick/commit/66ad6f6996147f06fa23507183727108f01fd473))
* **sidecar:** stop() kills a sidecar that ignores SIGTERM ([#4781](https://github.com/carrick-tools/carrick/issues/4781)) ([#4785](https://github.com/carrick-tools/carrick/issues/4785)) ([f5e4222](https://github.com/carrick-tools/carrick/commit/f5e422204002c707c8c68d73e808a467c965bd23))
* **sidecar:** the compiler engine's matched pass sets a service up as the scan does ([#5001](https://github.com/carrick-tools/carrick/issues/5001)) ([f71bf8e](https://github.com/carrick-tools/carrick/commit/f71bf8e6e681078bc9c375f2e15f90cdb91d9d04))
* **sidecar:** trace an unresolved value through ??, ||, ?:, array literals and in-tree calls ([#5557](https://github.com/carrick-tools/carrick/issues/5557)) ([#5588](https://github.com/carrick-tools/carrick/issues/5588)) ([18bdcf2](https://github.com/carrick-tools/carrick/commit/18bdcf2bca9502014c41a097a42858ec574055a0))
* **sidecar:** type places read the node a quote means, and the body of a reply ([#5550](https://github.com/carrick-tools/carrick/issues/5550), [#5551](https://github.com/carrick-tools/carrick/issues/5551)) ([#5553](https://github.com/carrick-tools/carrick/issues/5553)) ([5c72531](https://github.com/carrick-tools/carrick/commit/5c72531f7d493b2450207ed95a16d9998290a9b2))
* **site_rows:** a fact replaces a same-key base-path row at its call ([#4434](https://github.com/carrick-tools/carrick/issues/4434)) ([#4465](https://github.com/carrick-tools/carrick/issues/4465)) ([84e4a13](https://github.com/carrick-tools/carrick/commit/84e4a137d5db6e1cfe429a0d5516a214e301e3f7))
* **site_rows:** a fact replaces the old-path rows of its own request ([#4436](https://github.com/carrick-tools/carrick/issues/4436)) ([b106961](https://github.com/carrick-tools/carrick/commit/b106961442b6e1083355242c2b5fdbe8cfbc1640))
* **site_rows:** a fact that restates an old-path row keeps its graph role (0.3.157 lost rows) ([#4509](https://github.com/carrick-tools/carrick/issues/4509)) ([36a32a7](https://github.com/carrick-tools/carrick/commit/36a32a791092f43da8cf32c972225ea4ee519e4a))
* **site_rows:** a row keyed as another site row at the same call is that row's ([#4470](https://github.com/carrick-tools/carrick/issues/4470)) ([a1e4ad2](https://github.com/carrick-tools/carrick/commit/a1e4ad2bf5c4df8f009046439f27f1b51fe2be13))
* **skills:** the audit sets copies aside by whole words of the path, and sizes who-is-hit sub-agents by calls ([#5484](https://github.com/carrick-tools/carrick/issues/5484)) ([b796e4d](https://github.com/carrick-tools/carrick/commit/b796e4d2e4d4ed2d025d110d6f206dca61013775))
* **skills:** the audit skill classes similar functions by what they read, signature and a quoted difference ([#4896](https://github.com/carrick-tools/carrick/issues/4896)) ([caf0ba5](https://github.com/carrick-tools/carrick/commit/caf0ba5492b32669b74bf784e90e5029ad7c57b5))
* **skills:** the audit skill states its index, stops on an empty list and prices itself from a run ([#4887](https://github.com/carrick-tools/carrick/issues/4887)) ([8961910](https://github.com/carrick-tools/carrick/commit/8961910160054ed76aa57ab1a0941fc731c73755))
* **skills:** the audit's estimate is honest, every group is read once, and section D is one unit ([#5158](https://github.com/carrick-tools/carrick/issues/5158)) ([c58736f](https://github.com/carrick-tools/carrick/commit/c58736f24d20e16dd2dee4092506b56f55722284))
* Stop names a re-check that ran past its budget when an earlier Stop saw it running ([#5030](https://github.com/carrick-tools/carrick/issues/5030)) ([051d208](https://github.com/carrick-tools/carrick/commit/051d208224f2ec0a6594a5ddc82b1469ce3561ea))
* Stop names files that share a reason in one clause, not one sentence per file ([#5059](https://github.com/carrick-tools/carrick/issues/5059)) ([59b310a](https://github.com/carrick-tools/carrick/commit/59b310a6ea86c1a370784a21db6e1e149fbeda89))
* **trace:** a mount helper serves each caller's router under that caller's path ([#5320](https://github.com/carrick-tools/carrick/issues/5320)) ([a40fa2f](https://github.com/carrick-tools/carrick/commit/a40fa2fc613f58794cd66be0184fbae025588789))
* **trpc:** a removed procedure a client still calls states a break row ([#4559](https://github.com/carrick-tools/carrick/issues/4559)) ([a1027f8](https://github.com/carrick-tools/carrick/commit/a1027f8e4a98dce5452b5d55e0c1dfb423c409d1))
* **trpc:** judge a procedure pair from the consumer's own code ([#937](https://github.com/carrick-tools/carrick/issues/937) T-B) ([#4591](https://github.com/carrick-tools/carrick/issues/4591)) ([5016ae6](https://github.com/carrick-tools/carrick/commit/5016ae6e50c94a8a743ea5717da0628a39e6b1d6))
* **type-queue:** ask the side a failing stub waits on ([#5534](https://github.com/carrick-tools/carrick/issues/5534) item 2) ([#5561](https://github.com/carrick-tools/carrick/issues/5561)) ([f75e608](https://github.com/carrick-tools/carrick/commit/f75e60807d1854e098b02e68275935d6721b1c11))
* **upload:** every presigned S3 PUT names its Content-Length, zero included ([#4809](https://github.com/carrick-tools/carrick/issues/4809)) ([6ea2fc2](https://github.com/carrick-tools/carrick/commit/6ea2fc2faebdd05ee59d3afa147f4eff85ef1a49))
* **url-normalizer:** an expression path segment keeps its true row ([#4514](https://github.com/carrick-tools/carrick/issues/4514) T1) ([#4523](https://github.com/carrick-tools/carrick/issues/4523)) ([96a4308](https://github.com/carrick-tools/carrick/commit/96a4308c7ca0a9cd7cccd9cdfcb6a941775a1a67))
* **url:** a declared variable read as import.meta.env.X strips from a template base ([#4844](https://github.com/carrick-tools/carrick/issues/4844)) ([9867ea7](https://github.com/carrick-tools/carrick/commit/9867ea702251f9537b306e3c288853146e3d4346))
* **usage:** count a busy day from a per-day tally the timings trim does not drop ([#5366](https://github.com/carrick-tools/carrick/issues/5366)) ([917f829](https://github.com/carrick-tools/carrick/commit/917f829d822ea9a28aa42b0729ae2c3fbb55555d))
* **visitor:** name a wrapped callback on an exported object for its member ([#4957](https://github.com/carrick-tools/carrick/issues/4957)) ([df177cb](https://github.com/carrick-tools/carrick/commit/df177cbe25a96038a91b7d52be24676cf550a266))


### Refactoring

* **check-probe:** the judge's message rules are exported for the early check (no behaviour change) ([#4760](https://github.com/carrick-tools/carrick/issues/4760)) ([5e74ae2](https://github.com/carrick-tools/carrick/commit/5e74ae27312a789fa5aaa79bf5a40bee5d2567d3))
* **check:** the similar-function ranker can be written and read back ([#4034](https://github.com/carrick-tools/carrick/issues/4034) T3-2) ([#4438](https://github.com/carrick-tools/carrick/issues/4438)) ([3f883ca](https://github.com/carrick-tools/carrick/commit/3f883ca363e9afed7a5889b4ea8cdbafa61e89a3))
* **npm:** one readTextOrNull in fs-util instead of two private copies ([#5492](https://github.com/carrick-tools/carrick/issues/5492)) ([0e2ae78](https://github.com/carrick-tools/carrick/commit/0e2ae780c6b0ac84ae2bd1b63fcd9d00d9aefc63))
* **sidecar:** one declaration-walk helper; package-name copies held to one case table ([#5491](https://github.com/carrick-tools/carrick/issues/5491)) ([8b0b903](https://github.com/carrick-tools/carrick/commit/8b0b903da763cc94fd5f0c71785a3bc9076b200c))
* **sidecar:** one raw-TypeScript reader of a reply's HTTP status (T1) ([#4790](https://github.com/carrick-tools/carrick/issues/4790)) ([8f88238](https://github.com/carrick-tools/carrick/commit/8f88238b1979718c23262082ca7409faf115a637))


### Performance

* **compiler engine:** a PR run walks only the reverse import closure of its change (walk P4 part 2) ([#5459](https://github.com/carrick-tools/carrick/issues/5459)) ([92fc0ff](https://github.com/carrick-tools/carrick/commit/92fc0ff86c95f9fc3af58a5eaf2f6ba67d3ccd26))
* **compiler engine:** a tsrs signal hands back one question, not the whole infer request ([#5463](https://github.com/carrick-tools/carrick/issues/5463)) ([d4d5649](https://github.com/carrick-tools/carrick/commit/d4d5649bb4e65f917a19f7e43252d24a67be9be0))
* **compiler engine:** PR runs type only the aliases their change reaches ([#3105](https://github.com/carrick-tools/carrick/issues/3105)) ([#5413](https://github.com/carrick-tools/carrick/issues/5413)) ([61a59bd](https://github.com/carrick-tools/carrick/commit/61a59bdfdf0d4c5d9713d8eab83405f1d2ca556b))
* **compiler engine:** read the capture's files while types resolve ([#5423](https://github.com/carrick-tools/carrick/issues/5423)) ([2cfe4fe](https://github.com/carrick-tools/carrick/commit/2cfe4fe70a12667d9c9be6cebee00e507bb05e07))
* **compiler engine:** stop the implementations walk at the cap and search each node once per ask (carrick[#3374](https://github.com/carrick-tools/carrick/issues/3374)) ([#5457](https://github.com/carrick-tools/carrick/issues/5457)) ([cbd32cb](https://github.com/carrick-tools/carrick/commit/cbd32cb01e5415ee474019d77dc45577b0a3e051))
* **engine:** retype each consumer service at once, not one after another ([#5376](https://github.com/carrick-tools/carrick/issues/5376)) ([8a03d17](https://github.com/carrick-tools/carrick/commit/8a03d17d1f0deccaae7f4b6adcee3ac1d847913e))
* **held:** no twin pass after a request that changed no text ([#4567](https://github.com/carrick-tools/carrick/issues/4567)) ([604e236](https://github.com/carrick-tools/carrick/commit/604e2366ebf8f361924483201f872e44b2310367))
* **held:** the twin pass asks the compiler for all armed files at once ([#4568](https://github.com/carrick-tools/carrick/issues/4568)) ([1180f44](https://github.com/carrick-tools/carrick/commit/1180f44ee306111e51f32cb5c229a0c94e951038))
* **hook:** run the post-edit probe beside the fact lines ([#4594](https://github.com/carrick-tools/carrick/issues/4594)) ([1ca6194](https://github.com/carrick-tools/carrick/commit/1ca61948b3ab9a43bc0f0dac74eb5a140daa8e68))
* **local-mode:** one --each probe reads once ([#4389](https://github.com/carrick-tools/carrick/issues/4389)) ([#4507](https://github.com/carrick-tools/carrick/issues/4507)) ([3606814](https://github.com/carrick-tools/carrick/commit/3606814ceef21eeb3ceb3a013974d2f60ae5d643))
* **local-mode:** the probe reads a kept file, not every blob ([#4034](https://github.com/carrick-tools/carrick/issues/4034) T3-3) ([#4469](https://github.com/carrick-tools/carrick/issues/4469)) ([ecf8c8a](https://github.com/carrick-tools/carrick/commit/ecf8c8acc5451fa1e0edf47e5df3d26f15dc62a0))
* **npm:** keep the snapshot's repos array in a small file (carrick[#5196](https://github.com/carrick-tools/carrick/issues/5196)) ([#5198](https://github.com/carrick-tools/carrick/issues/5198)) ([9edffef](https://github.com/carrick-tools/carrick/commit/9edffefad676df5a498554713057277300c5818d))
* **scan:** split and cut the file reader's answers wait ([#5419](https://github.com/carrick-tools/carrick/issues/5419)) ([d26c196](https://github.com/carrick-tools/carrick/commit/d26c1963b1092c33b2fee10840eb94aa7151a589))
* **sidecar:** capture self-check reads diagnostics for the stub's own files only ([#5386](https://github.com/carrick-tools/carrick/issues/5386)) ([#5387](https://github.com/carrick-tools/carrick/issues/5387)) ([49db20d](https://github.com/carrick-tools/carrick/commit/49db20deffe5ca1c2e01bdb597b6b9017019f007))
* **sidecar:** index the Deno resolver's package table once per project ([#5388](https://github.com/carrick-tools/carrick/issues/5388)) ([#5390](https://github.com/carrick-tools/carrick/issues/5390)) ([16a334c](https://github.com/carrick-tools/carrick/commit/16a334c46ee09e02510fb288be235ba8b68bb31a))
* **sidecar:** keep the Deno resolver's answers across program rebuilds ([#5389](https://github.com/carrick-tools/carrick/issues/5389)) ([#5391](https://github.com/carrick-tools/carrick/issues/5391)) ([ec8739d](https://github.com/carrick-tools/carrick/commit/ec8739d978e59aa278fafd4af74b9260e95b7170))
* **sidecar:** name implementations without TypeScript's display mapping (R2-3) ([#5403](https://github.com/carrick-tools/carrick/issues/5403)) ([d2b2131](https://github.com/carrick-tools/carrick/commit/d2b2131f7a2d56f204b34c1b1be48ffa54242d49))


### Documentation

* add carrick-audit to the task skills reference ([#5147](https://github.com/carrick-tools/carrick/issues/5147)) ([1a290e1](https://github.com/carrick-tools/carrick/commit/1a290e1dc046e145715c09aaaed56b0429356f2a))
* **check:** .carrick/probe/, the kept reads --no-rescan answers from ([#4034](https://github.com/carrick-tools/carrick/issues/4034) T3-docs) ([#4506](https://github.com/carrick-tools/carrick/issues/4506)) ([26e522c](https://github.com/carrick-tools/carrick/commit/26e522c16d25e8de4011624b86630186c8f4454b))
* **init:** what init hides from git, what it leaves to the team, and how new skills arrive ([#4905](https://github.com/carrick-tools/carrick/issues/4905)) ([ef54ee4](https://github.com/carrick-tools/carrick/commit/ef54ee44b34aa101fb1bf8b47daeb2003d302c3a))
* **local-mode:** a changed operation name lists the calls it strands ([#5375](https://github.com/carrick-tools/carrick/issues/5375)) ([92c6af9](https://github.com/carrick-tools/carrick/commit/92c6af9c95343b229d87759c9c735ae9068a2bbb))
* **local-mode:** a shared file's re-check reads its readers ([#4412](https://github.com/carrick-tools/carrick/issues/4412)) ([#4475](https://github.com/carrick-tools/carrick/issues/4475)) ([4bd8145](https://github.com/carrick-tools/carrick/commit/4bd8145168357600b8e850e071cd038cc16920ee))
* **readme:** GitHub App first, five skills, get_findings, no Action workflow ([#5188](https://github.com/carrick-tools/carrick/issues/5188)) ([83e4ce3](https://github.com/carrick-tools/carrick/commit/83e4ce3bf4f8ff90d919910090e5e8a46a15877c))
* **readme:** the census row and the pull request line match the product ([#5189](https://github.com/carrick-tools/carrick/issues/5189)) ([#5239](https://github.com/carrick-tools/carrick/issues/5239)) ([026668b](https://github.com/carrick-tools/carrick/commit/026668b7aee16da48ca2213170dd3911762baef9))
* **task-skills:** carrick-drift reads its pairs from get_project_map ([#5131](https://github.com/carrick-tools/carrick/issues/5131)) ([251d725](https://github.com/carrick-tools/carrick/commit/251d7250e4cf58c8bc0d89a92e82d33476cc9cdf))
* **task-skills:** carrick-reuse is the targeted check only ([#5135](https://github.com/carrick-tools/carrick/issues/5135)) ([7d28038](https://github.com/carrick-tools/carrick/commit/7d280381c65c9a888725cf2ec9ce1ac42b64725c))
* **task-skills:** which agent's files init writes, the temp-file exclude line, and a team's committed files ([#4992](https://github.com/carrick-tools/carrick/issues/4992)) ([7367114](https://github.com/carrick-tools/carrick/commit/73671141a5b751030ba2de168b4e6765ff27a35d))
* the audit covers the whole project and waits for a go-ahead ([#5150](https://github.com/carrick-tools/carrick/issues/5150)) ([35fae19](https://github.com/carrick-tools/carrick/commit/35fae19e3670db9db0998d2d87b3c31c12b5c57a))
* the Carrick section in AGENTS.md is one line, and the rules are in .carrick/RULES.md ([#5066](https://github.com/carrick-tools/carrick/issues/5066)) ([b90c155](https://github.com/carrick-tools/carrick/commit/b90c155c7dc60aff02f54ee9540bf65e9024f7bc))
* the census row of the skills reference matches the skill ([#5255](https://github.com/carrick-tools/carrick/issues/5255)) ([6d9c3b6](https://github.com/carrick-tools/carrick/commit/6d9c3b65fac23e073df1bc07742099bef36ca8d1))
* **update-check:** hook entries call the launcher, not a bare carrick ([#4763](https://github.com/carrick-tools/carrick/issues/4763)) ([c821e03](https://github.com/carrick-tools/carrick/commit/c821e0351c439280409576aa2ddf6fa97aac4118))


### CI/CD

* **plugin:** install the packed package on Node 26, the newest current line ([#4761](https://github.com/carrick-tools/carrick/issues/4761)) ([2e736e8](https://github.com/carrick-tools/carrick/commit/2e736e8d5dccd82767b549739989b4e9a4d02fc5))
* rebalance Rust test shards and install nextest from a pinned binary ([#4566](https://github.com/carrick-tools/carrick/issues/4566)) ([2c6230d](https://github.com/carrick-tools/carrick/commit/2c6230dc0d87c4d66d972f3e60de0e1f9a0bacc1))
* resolve "latest" to the newest release that carries the Linux asset ([#4454](https://github.com/carrick-tools/carrick/issues/4454)) ([563e9bd](https://github.com/carrick-tools/carrick/commit/563e9bd7c0084f3c597bed90e228b69d0bd93e97)), closes [#4451](https://github.com/carrick-tools/carrick/issues/4451)
* shed the slowest Rust test shards onto the lightest ([#4580](https://github.com/carrick-tools/carrick/issues/4580)) ([0e447de](https://github.com/carrick-tools/carrick/commit/0e447dec489aac1375f4d70c3c41f4123d9b2474))
* **sidecar:** the shard runner kills and names a hung test file ([#4752](https://github.com/carrick-tools/carrick/issues/4752)) ([#4757](https://github.com/carrick-tools/carrick/issues/4757)) ([da23e6a](https://github.com/carrick-tools/carrick/commit/da23e6a580cdf583f3500193630f70cd4b63c9c6))

## [0.3.214](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.213...carrick-v0.3.214) (2026-12-15)


### Bug Fixes

* **sidecar:** trace an unresolved value through ??, ||, ?:, array literals and in-tree calls ([#5557](https://github.com/carrick-tools/carrick/issues/5557)) ([#5588](https://github.com/carrick-tools/carrick/issues/5588)) ([18bdcf2](https://github.com/carrick-tools/carrick/commit/18bdcf2bca9502014c41a097a42858ec574055a0))

## [0.3.213](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.212...carrick-v0.3.213) (2026-12-15)


### Bug Fixes

* **claim_queue:** queue a site only where its labelled member holds an operation claim ([#5585](https://github.com/carrick-tools/carrick/issues/5585)) ([5f894d5](https://github.com/carrick-tools/carrick/commit/5f894d5b00401d36f819d344e1e77cf09ffb9196)), closes [#5583](https://github.com/carrick-tools/carrick/issues/5583)
* **scanner:** read a conditional query tail as a query ([#5563](https://github.com/carrick-tools/carrick/issues/5563)) ([#5582](https://github.com/carrick-tools/carrick/issues/5582)) ([060faa8](https://github.com/carrick-tools/carrick/commit/060faa806a2ff99e441523f6491b3de3fb6b9fca))

## [0.3.212](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.211...carrick-v0.3.212) (2026-12-15)


### Features

* **sidecar:** CARRICK_TYPE_ENGINE=tsrs-all lets the tsrs engine answer projects that are not Deno ([#5567](https://github.com/carrick-tools/carrick/issues/5567)) ([#5569](https://github.com/carrick-tools/carrick/issues/5569)) ([cecc995](https://github.com/carrick-tools/carrick/commit/cecc9954e1a01f404aff94e035b53644c63c2cc9))


### Bug Fixes

* **sidecar:** an any left by an unresolved import never reads as declared ([#5557](https://github.com/carrick-tools/carrick/issues/5557)) ([#5570](https://github.com/carrick-tools/carrick/issues/5570)) ([868afa7](https://github.com/carrick-tools/carrick/commit/868afa701ddffea089d2db5d741d1c927284989d))

## [0.3.211](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.210...carrick-v0.3.211) (2026-12-15)


### Bug Fixes

* **sidecar:** compiler engine reads an unbuilt bundled workspace package from its source ([#5554](https://github.com/carrick-tools/carrick/issues/5554)) ([#5562](https://github.com/carrick-tools/carrick/issues/5562)) ([753fc65](https://github.com/carrick-tools/carrick/commit/753fc65e618c555038738e7a46859d204d3c9bbf))
* **sidecar:** type places read the node a quote means, and the body of a reply ([#5550](https://github.com/carrick-tools/carrick/issues/5550), [#5551](https://github.com/carrick-tools/carrick/issues/5551)) ([#5553](https://github.com/carrick-tools/carrick/issues/5553)) ([5c72531](https://github.com/carrick-tools/carrick/commit/5c72531f7d493b2450207ed95a16d9998290a9b2))
* **type-queue:** ask the side a failing stub waits on ([#5534](https://github.com/carrick-tools/carrick/issues/5534) item 2) ([#5561](https://github.com/carrick-tools/carrick/issues/5561)) ([f75e608](https://github.com/carrick-tools/carrick/commit/f75e60807d1854e098b02e68275935d6721b1c11))

## [0.3.210](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.209...carrick-v0.3.210) (2026-12-15)


### Features

* **scanner:** a claim row reads injected, caller parameters render, quotes tolerate whitespace (R11a) ([#5544](https://github.com/carrick-tools/carrick/issues/5544)) ([e34a0c7](https://github.com/carrick-tools/carrick/commit/e34a0c795eb2ce89642e71bd61ab4cacd192044c))
* **scanner:** an unresolved claim row pairs with nothing (W3) ([#5535](https://github.com/carrick-tools/carrick/issues/5535)) ([7ab0c2e](https://github.com/carrick-tools/carrick/commit/7ab0c2e6ba44a97024f018e3aa236d14b193caf7))
* **scanner:** list the helpers waiting call sites stop on (claim_queue) ([#5525](https://github.com/carrick-tools/carrick/issues/5525)) ([dbe151f](https://github.com/carrick-tools/carrick/commit/dbe151f70a749979e5b4994243d9b87f996f1783))
* **scanner:** question statuses as stop words on waiting sites; message and socket claim cases ([#5532](https://github.com/carrick-tools/carrick/issues/5532)) ([#5543](https://github.com/carrick-tools/carrick/issues/5543)) ([fbb7700](https://github.com/carrick-tools/carrick/commit/fbb770089de1717e0aabb68e964f763bb2acedb5))
* **scanner:** read a wrapper of another package where it stands, so its call sites join the queue ([#5540](https://github.com/carrick-tools/carrick/issues/5540)) ([a82b814](https://github.com/carrick-tools/carrick/commit/a82b814770345d9e61019ac5bbf2ec6a7dee5e8b))
* **scanner:** read kept wrapper answers on every run; hold back a changed wrapper's rows from the PR delta; reader-off switch ([#5541](https://github.com/carrick-tools/carrick/issues/5541)) ([8fcfd5b](https://github.com/carrick-tools/carrick/commit/8fcfd5b8adc7152f38222d686580a7b0ff0a3c51))
* **scanner:** state rows from kept house claims at the sites that wait on their wrapper (W2, first half) ([#5533](https://github.com/carrick-tools/carrick/issues/5533)) ([eb0b5b3](https://github.com/carrick-tools/carrick/commit/eb0b5b3efb9634aa120718880169f8e1d9a895d1))
* **sidecar:** list the type sides matched pairs wait on in the blob (type_queue) ([#5523](https://github.com/carrick-tools/carrick/issues/5523)) ([03eac02](https://github.com/carrick-tools/carrick/commit/03eac02f2f093c9aa8da14592bbecd1630bbd3bf))
* **sidecar:** read a queued side's type at the place a model found, as a stated type (T3) ([#5528](https://github.com/carrick-tools/carrick/issues/5528)) ([5196b6b](https://github.com/carrick-tools/carrick/commit/5196b6b37216668c64985fe99228e21761faa93f))


### Bug Fixes

* **scanner:** a --no-upload run that writes a question queue leaves its scan row open ([#5529](https://github.com/carrick-tools/carrick/issues/5529)) ([64fe2e8](https://github.com/carrick-tools/carrick/commit/64fe2e8213411d7344728bf34394469a3b1c9457))
* **sidecar:** a model-found place reads a built schema, a declaration, and another package's file ([#5542](https://github.com/carrick-tools/carrick/issues/5542)) ([444d85b](https://github.com/carrick-tools/carrick/commit/444d85b7e37a7525c1903985d31c9dfd561349d2))
* **sidecar:** a request schema place reads the schema's input; a missing function counts occurrences over the file ([#5545](https://github.com/carrick-tools/carrick/issues/5545)) ([32af289](https://github.com/carrick-tools/carrick/commit/32af289e31df3b69a08963fbf9aea915465063ab))

## [0.3.209](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.208...carrick-v0.3.209) (2026-12-14)


### Bug Fixes

* **scanner:** a body written in a helper's request options is the call's request ([#5495](https://github.com/carrick-tools/carrick/issues/5495)) ([#5502](https://github.com/carrick-tools/carrick/issues/5502)) ([2ca476b](https://github.com/carrick-tools/carrick/commit/2ca476bf4f476b4fb430e52ba7edb198be85034b))
* **scanner:** a file route built by a helper call reads its handler at the callback ([#5501](https://github.com/carrick-tools/carrick/issues/5501)) ([1a6d49c](https://github.com/carrick-tools/carrick/commit/1a6d49c16c8678ce5fd6efdeb86d7014f7966ea0))

## [0.3.208](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.207...carrick-v0.3.208) (2026-12-14)


### Features

* **sidecar:** capture emits, writes and self-checks only what the surface reaches ([#5499](https://github.com/carrick-tools/carrick/issues/5499)) ([768a1d7](https://github.com/carrick-tools/carrick/commit/768a1d7edbb65f8009708a58d89b4f93def9503e))
* **sidecar:** carrick __tsq compiler tools from the engine's loader ([#5522](https://github.com/carrick-tools/carrick/issues/5522)) ([f99c002](https://github.com/carrick-tools/carrick/commit/f99c002b3750209e740d3bbd9e9cc57ae32a95f6))
* type a GraphQL call from the served schema when its generated module is absent ([#5500](https://github.com/carrick-tools/carrick/issues/5500)) ([#5508](https://github.com/carrick-tools/carrick/issues/5508)) ([0cfc510](https://github.com/carrick-tools/carrick/commit/0cfc51060d79670d0bba446c05ffd62c53203752))
* **walk:** say in one info line why a pull request run walks a service whole ([#5489](https://github.com/carrick-tools/carrick/issues/5489)) ([499551a](https://github.com/carrick-tools/carrick/commit/499551a07bb6a0178a215d65c272ae242471b19a))


### Bug Fixes

* **sidecar:** a status read off an Error object is an error status ([#5511](https://github.com/carrick-tools/carrick/issues/5511)) ([#5514](https://github.com/carrick-tools/carrick/issues/5514)) ([e69971b](https://github.com/carrick-tools/carrick/commit/e69971bb538c28cd7e546de1e63196a32fe04100))
* **sidecar:** read a client method's result as the body it parsed, without members its callback adds ([#5515](https://github.com/carrick-tools/carrick/issues/5515)) ([41a6406](https://github.com/carrick-tools/carrick/commit/41a64069f9877dc139f99c7bdbd2c817e5be6605))
* **sidecar:** read a kept or returned client promise as the body it parsed ([#5518](https://github.com/carrick-tools/carrick/issues/5518)) ([66ad6f6](https://github.com/carrick-tools/carrick/commit/66ad6f6996147f06fa23507183727108f01fd473))


### Refactoring

* **npm:** one readTextOrNull in fs-util instead of two private copies ([#5492](https://github.com/carrick-tools/carrick/issues/5492)) ([0e2ae78](https://github.com/carrick-tools/carrick/commit/0e2ae780c6b0ac84ae2bd1b63fcd9d00d9aefc63))
* **sidecar:** one declaration-walk helper; package-name copies held to one case table ([#5491](https://github.com/carrick-tools/carrick/issues/5491)) ([8b0b903](https://github.com/carrick-tools/carrick/commit/8b0b903da763cc94fd5f0c71785a3bc9076b200c))

## [0.3.207](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.206...carrick-v0.3.207) (2026-12-13)


### Performance

* **compiler engine:** a PR run walks only the reverse import closure of its change (walk P4 part 2) ([#5459](https://github.com/carrick-tools/carrick/issues/5459)) ([92fc0ff](https://github.com/carrick-tools/carrick/commit/92fc0ff86c95f9fc3af58a5eaf2f6ba67d3ccd26))

## [0.3.206](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.205...carrick-v0.3.206) (2026-12-12)


### Features

* **sidecar:** the capture stage line says how much of the stub the surface reaches ([#5480](https://github.com/carrick-tools/carrick/issues/5480)) ([e85862b](https://github.com/carrick-tools/carrick/commit/e85862b7b2467eab333b6db9920332d76ec0e683))
* **skills:** the audit says who each fix item reaches, maps what leaves the system, and groups its fix list ([#5478](https://github.com/carrick-tools/carrick/issues/5478)) ([ccd21cf](https://github.com/carrick-tools/carrick/commit/ccd21cf06d15e094fe3a800b86ac9d2be6d52baf))


### Bug Fixes

* **skills:** the audit sets copies aside by whole words of the path, and sizes who-is-hit sub-agents by calls ([#5484](https://github.com/carrick-tools/carrick/issues/5484)) ([b796e4d](https://github.com/carrick-tools/carrick/commit/b796e4d2e4d4ed2d025d110d6f206dca61013775))

## [0.3.205](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.204...carrick-v0.3.205) (2026-12-12)


### Features

* **boundary:** save an unparsed declaration text on the service boundary ([#4226](https://github.com/carrick-tools/carrick/issues/4226)) ([#4650](https://github.com/carrick-tools/carrick/issues/4650)) ([d6a4653](https://github.com/carrick-tools/carrick/commit/d6a46532bff8f90f3ed41bf2411c292e078ad6dd))
* **check:** PR run lists what each added function may already exist as (cloud[#3490](https://github.com/carrick-tools/carrick/issues/3490) T3a) ([#4409](https://github.com/carrick-tools/carrick/issues/4409)) ([ed34d46](https://github.com/carrick-tools/carrick/commit/ed34d46d3c5a0446474b8c4e942d4f8fb42541cb))
* **check:** print possible pairs a model found for the changed files ([#4982](https://github.com/carrick-tools/carrick/issues/4982)) ([48181fb](https://github.com/carrick-tools/carrick/commit/48181fb7e04c5ffbab1caea0f83e191595b348b6))
* **cli:** stop offering the old way to build an index ([#5088](https://github.com/carrick-tools/carrick/issues/5088)) ([261960c](https://github.com/carrick-tools/carrick/commit/261960cd16b3fdf132530005f5924a858e782cab))
* **compiler engine:** a schema-validated request names its schema's declaration ([#2148](https://github.com/carrick-tools/carrick/issues/2148) H3) ([#4417](https://github.com/carrick-tools/carrick/issues/4417)) ([2b3d12a](https://github.com/carrick-tools/carrick/commit/2b3d12ae3b7f840d40c9279fbabf4b5f2411fced))
* **compiler engine:** a tsrs print in TypeScript 6's form (tsrs T4) ([#5437](https://github.com/carrick-tools/carrick/issues/5437)) ([2858eeb](https://github.com/carrick-tools/carrick/commit/2858eeb18b24feafb77366c5b84b8da5c41fb2db))
* **compiler engine:** answer infer on tsrs through a checker facade (tsrs T3) ([#5434](https://github.com/carrick-tools/carrick/issues/5434)) ([05ba94c](https://github.com/carrick-tools/carrick/commit/05ba94c10280dd9d48224ca8f20a6259639afec1))
* **compiler engine:** count the tsrs bridge's calls and re-anchorings, keep a fall-back's response ([#5440](https://github.com/carrick-tools/carrick/issues/5440)) ([73591d9](https://github.com/carrick-tools/carrick/commit/73591d93d37cc94abdd1b698bd4e1f7950df272f))
* **compiler engine:** every answer names the declared home of the type it printed ([#2148](https://github.com/carrick-tools/carrick/issues/2148) H1) ([#4338](https://github.com/carrick-tools/carrick/issues/4338)) ([8cd419e](https://github.com/carrick-tools/carrick/commit/8cd419ea8a5f4017af5df83ba4f1eef21e4c8106))
* **compiler engine:** go-to-definition on tsrs without the language service (T6) ([#5445](https://github.com/carrick-tools/carrick/issues/5445)) ([ec28999](https://github.com/carrick-tools/carrick/commit/ec289993c5126b9d89a04723c80bff91982ee2fa))
* **compiler engine:** judge a procedure call by the consumer's own code in the retype ([#937](https://github.com/carrick-tools/carrick/issues/937) T-A) ([#4578](https://github.com/carrick-tools/carrick/issues/4578)) ([f49ba0c](https://github.com/carrick-tools/carrick/commit/f49ba0cc04a473d78326ad699aa2a570880e0695))
* **compiler engine:** pin and build the tsrs crates in crates/tsrs-bridge ([#5428](https://github.com/carrick-tools/carrick/issues/5428)) ([6212b7c](https://github.com/carrick-tools/carrick/commit/6212b7c44bba65ac2d6694939fed2365db34cb6e))
* **compiler engine:** ship carrick-tsrs.node beside the binary ([#5430](https://github.com/carrick-tools/carrick/issues/5430)) ([34f190e](https://github.com/carrick-tools/carrick/commit/34f190ed4a8497153a49c1915d31d703e1f9274b))
* **compiler engine:** split the prescreen log line into add time, answer time, reached and carried calls ([#5458](https://github.com/carrick-tools/carrick/issues/5458)) ([0be9505](https://github.com/carrick-tools/carrick/commit/0be9505541b3abdb86179799f115f887e84c66bc))
* **compiler engine:** the unwidened pass on the tsrs bridge builds no TypeScript 6 program (tsrs T5) ([#5444](https://github.com/carrick-tools/carrick/issues/5444)) ([4f28fc7](https://github.com/carrick-tools/carrick/commit/4f28fc718110f51797f613252e2ac316fa1444a9))
* **compiler-engine:** log program build time and file count at info (A1 F-time) ([#5365](https://github.com/carrick-tools/carrick/issues/5365)) ([b3faf78](https://github.com/carrick-tools/carrick/commit/b3faf78abe524eae40e23833ead91953cc777748))
* **compiler-engine:** write_shadow action for a held-open compiler ([#4491](https://github.com/carrick-tools/carrick/issues/4491)) ([bc12519](https://github.com/carrick-tools/carrick/commit/bc125191a516322efe3cc1db29c07da697fb3cb6))
* **doctor:** tell why the compiler check holds nothing ([#5133](https://github.com/carrick-tools/carrick/issues/5133) T1) ([#5138](https://github.com/carrick-tools/carrick/issues/5138)) ([705d525](https://github.com/carrick-tools/carrick/commit/705d52531f8a7ca060f3dcd642c666e95fcc0696))
* **editor:** break on save marks the line that caused the break ([#5254](https://github.com/carrick-tools/carrick/issues/5254)) ([2e60bee](https://github.com/carrick-tools/carrick/commit/2e60beea02521a8bc5701d718e9e11ba07f5ec4a))
* **editor:** carrick.findSimilar, an on-demand find similar functions command ([#5274](https://github.com/carrick-tools/carrick/issues/5274)) ([f19171b](https://github.com/carrick-tools/carrick/commit/f19171b51c3e4aca4a4da241f1c01eab3354f287))
* **editor:** the status bar says what the last check covered ([#5256](https://github.com/carrick-tools/carrick/issues/5256)) ([773cad1](https://github.com/carrick-tools/carrick/commit/773cad199b08d57cba19482a6c586a2504d338a4))
* **engine:** a push run says what reusing stored answers would take (log only) ([#5464](https://github.com/carrick-tools/carrick/issues/5464)) ([28e190a](https://github.com/carrick-tools/carrick/commit/28e190a98fb62008fdc74995f861f10212233d9f))
* **engine:** export the judge's GraphQL rules for the held check (S-G1) ([#4679](https://github.com/carrick-tools/carrick/issues/4679)) ([6e00de1](https://github.com/carrick-tools/carrick/commit/6e00de19bd6072afa592f2f7fca709562bf4c0f8))
* **engine:** one wire rule and the judge's tolerances for the held check; site finder action (S1) ([#4527](https://github.com/carrick-tools/carrick/issues/4527)) ([116e0e3](https://github.com/carrick-tools/carrick/commit/116e0e31c78588ff53066d2a37b17ff95d7a2f0f))
* **facts:** a fn or op line names the callers proven on disk and counts the rest ([#5185](https://github.com/carrick-tools/carrick/issues/5185)) ([25222d1](https://github.com/carrick-tools/carrick/commit/25222d150aad97afd20bfd83e7f53dae3c929a8b))
* **facts:** contract line and chain line on by default; off with "0" ([#4664](https://github.com/carrick-tools/carrick/issues/4664)) ([24d1508](https://github.com/carrick-tools/carrick/commit/24d1508f41e5080b92727b430ee45c194e1ba6ba))
* **facts:** name a changed file's caller at its moved line ([#5195](https://github.com/carrick-tools/carrick/issues/5195)) ([2e0d903](https://github.com/carrick-tools/carrick/commit/2e0d90301733d612288fe7432af31f553db3c7aa))
* **facts:** name the caller files when no caller can be proven ([#5199](https://github.com/carrick-tools/carrick/issues/5199)) ([f2a8089](https://github.com/carrick-tools/carrick/commit/f2a80890e89f11775ea0928149fb7362f8da224e))
* **facts:** say what a route in another repo accepts when its client file is read ([#5210](https://github.com/carrick-tools/carrick/issues/5210)) ([568730d](https://github.com/carrick-tools/carrick/commit/568730d0ff58a0e65f9152e17a31162a6897a9fd))
* **facts:** say when an edit leaves a stored route or call site unwritten ([#5238](https://github.com/carrick-tools/carrick/issues/5238)) ([d6002b7](https://github.com/carrick-tools/carrick/commit/d6002b74b45452816b556f67c780ca215dd9037f))
* **facts:** the laptop hook prints request-direction contract lines (A6-L) ([#4646](https://github.com/carrick-tools/carrick/issues/4646)) ([09ffad0](https://github.com/carrick-tools/carrick/commit/09ffad0d0dd04f565834c4cf850e757717052567))
* **facts:** the request line follows its own response line, and new code that calls the sender reaches it ([#5212](https://github.com/carrick-tools/carrick/issues/5212)) ([ae70b82](https://github.com/carrick-tools/carrick/commit/ae70b821742e388231fcebabe808979319d31ed8))
* **held:** an early break's sentence is true for the edited side ([#4767](https://github.com/carrick-tools/carrick/issues/4767)) ([a5c9d40](https://github.com/carrick-tools/carrick/commit/a5c9d4040359e527d36eab5a9b636523744201cf))
* **held:** cap live worktree slots, add an off switch (T3) ([#5117](https://github.com/carrick-tools/carrick/issues/5117)) ([d5192fa](https://github.com/carrick-tools/carrick/commit/d5192fa9082d47284cfd77ed993854dabdc5aad7))
* **held:** check a route whose reply already differs from its caller's type, leaving out the properties that differ ([#5277](https://github.com/carrick-tools/carrick/issues/5277)) ([d5b9558](https://github.com/carrick-tools/carrick/commit/d5b95587d6521c6f75604f468d616f30713b4646))
* **held:** check what a route accepts, from its callers' sent types ([#5287](https://github.com/carrick-tools/carrick/issues/5287)) ([06ad66f](https://github.com/carrick-tools/carrick/commit/06ad66f9dc73dfe4150580150bc0cdb636125655))
* **held:** clone main's shadow for a worktree ([#5114](https://github.com/carrick-tools/carrick/issues/5114)) ([21ebeef](https://github.com/carrick-tools/carrick/commit/21ebeefd02680a84cf41c0df76e31be916c9df31))
* **held:** fact store and check overlay for GraphQL send-form rows (L-G1a) ([#4681](https://github.com/carrick-tools/carrick/issues/4681)) ([3eed7dd](https://github.com/carrick-tools/carrick/commit/3eed7dd67d7949d6d578a069cc4950d6746d92cf))
* **held:** one LSP framer and the Engine interface (part 3 T3) ([#4492](https://github.com/carrick-tools/carrick/issues/4492)) ([af9fa95](https://github.com/carrick-tools/carrick/commit/af9fa95f1c4b42b30f44032a8e52791e2b40996c))
* **held:** place checks at the producer's send positions and read them in the runtime (part 3 L1 + L2) ([#4528](https://github.com/carrick-tools/carrick/issues/4528)) ([ad399c2](https://github.com/carrick-tools/carrick/commit/ad399c2eed31b02ef88bb1ca91f2b354229422eb))
* **held:** place, arm and attribute route checks (part 3 T4) ([#4489](https://github.com/carrick-tools/carrick/issues/4489)) ([df86d80](https://github.com/carrick-tools/carrick/commit/df86d80be0e6bb20867153e9d51578cd08e8318a))
* **held:** serve a worktree edit from a clone of main's shadow ([#5038](https://github.com/carrick-tools/carrick/issues/5038) T2) ([#5115](https://github.com/carrick-tools/carrick/issues/5115)) ([0a854d9](https://github.com/carrick-tools/carrick/commit/0a854d9bccb1bf297d048505c3b1e9baf8ba2ade))
* **held:** show what the compiler check does not check ([#4897](https://github.com/carrick-tools/carrick/issues/4897)) ([ccc346f](https://github.com/carrick-tools/carrick/commit/ccc346f88bb6a21af2e34a04f834750f45ae2243))
* **held:** the compiler check is on by default ([#4910](https://github.com/carrick-tools/carrick/issues/4910)) ([49fde03](https://github.com/carrick-tools/carrick/commit/49fde0343c1a602da53371ed831363b9003f3b5b))
* **held:** the daemon knows its build; a daemon of another build is replaced ([#4629](https://github.com/carrick-tools/carrick/issues/4629)) ([9109967](https://github.com/carrick-tools/carrick/commit/9109967cc95800f126c13a3f645edcc7c46aaaee))
* **held:** the daemon's request log names where each answer's time went ([#4563](https://github.com/carrick-tools/carrick/issues/4563)) ([2f69eac](https://github.com/carrick-tools/carrick/commit/2f69eac8aa2a7d3018be1aa47b90d3cca117adf8))
* **held:** the early answer states a socket emit break and the re-check confirms it ([#4777](https://github.com/carrick-tools/carrick/issues/4777)) ([24d9e0d](https://github.com/carrick-tools/carrick/commit/24d9e0daaff25f0327177126b7cc7ff97ca2d600))
* **held:** the early check reads a socket emit against the listener's type ([#4766](https://github.com/carrick-tools/carrick/issues/4766)) ([e880455](https://github.com/carrick-tools/carrick/commit/e88045546f0ff70c0597e69063675701f5b0d628))
* **held:** the held compiler arms GraphQL resolver rows; early answer joins part 2 by label (L-G1b) ([#4684](https://github.com/carrick-tools/carrick/issues/4684)) ([b941486](https://github.com/carrick-tools/carrick/commit/b941486a022b696743152f4b0bc49cc37f38e0ac))
* **held:** the store query and join a socket early check will read (unwired) ([#4758](https://github.com/carrick-tools/carrick/issues/4758)) ([2fcff1e](https://github.com/carrick-tools/carrick/commit/2fcff1ece66b53ba13c62d838f6d57068d6e0423))
* **hook:** a dropped fact-line candidate saves its stop word ([#4607](https://github.com/carrick-tools/carrick/issues/4607)) ([67e3c51](https://github.com/carrick-tools/carrick/commit/67e3c513e038bc8428fb6bdbb6288cfb5612ddf1))
* **hook:** a similar row says which repo it is in and whether this machine has it ([#4549](https://github.com/carrick-tools/carrick/issues/4549)) ([fa0e0be](https://github.com/carrick-tools/carrick/commit/fa0e0be189ee06e2be9d05d14428de04407b7eee))
* **hook:** name the line that caused a break when it is in another file ([#5283](https://github.com/carrick-tools/carrick/issues/5283)) ([fa82c16](https://github.com/carrick-tools/carrick/commit/fa82c160e45983ae8b8dbab184feb04c4fefa60f))
* **hooks:** one entry with an early answer; the held lane deleted (B1) ([#4623](https://github.com/carrick-tools/carrick/issues/4623)) ([a98fc96](https://github.com/carrick-tools/carrick/commit/a98fc96cacc2301d0205b2cf576abeefe8b98a91))
* **hooks:** state which index each part reads, and start the move on a new fact file (Refs [#3434](https://github.com/carrick-tools/carrick/issues/3434)) ([#4596](https://github.com/carrick-tools/carrick/issues/4596)) ([0b1db2c](https://github.com/carrick-tools/carrick/commit/0b1db2c562e96a7404397f8395691e27d364fa3f))
* **hooks:** the compiler engine's verdict rides part 2's late carrier (part 3 T9) ([#4564](https://github.com/carrick-tools/carrick/issues/4564)) ([6b888cd](https://github.com/carrick-tools/carrick/commit/6b888cda44975a7e0940dba3e173db3e1d2fc29d))
* **hook:** tell an agent in a linked worktree where the rules file is ([#5134](https://github.com/carrick-tools/carrick/issues/5134)) ([#5136](https://github.com/carrick-tools/carrick/issues/5136)) ([24deb4d](https://github.com/carrick-tools/carrick/commit/24deb4d20d1d5413ffd90d74d96329df9ea4b8ab))
* **hook:** the edit lists the indexed functions a new function may already exist as ([#3490](https://github.com/carrick-tools/carrick/issues/3490) T2) ([#4364](https://github.com/carrick-tools/carrick/issues/4364)) ([d46726a](https://github.com/carrick-tools/carrick/commit/d46726a323b333a659ef232412eb04e294df7589))
* **hook:** the re-check confirms an early call item by its place ([#4769](https://github.com/carrick-tools/carrick/issues/4769)) ([d3af5f0](https://github.com/carrick-tools/carrick/commit/d3af5f021a5b3a964f013e32cb965eb8fc5d7719))
* **init:** a task skill new in a release reaches an existing install ([#4893](https://github.com/carrick-tools/carrick/issues/4893)) ([4e187ed](https://github.com/carrick-tools/carrick/commit/4e187edb487b372f0dad7e22197ad523bb044223))
* **init:** allow Carrick's MCP tools in the settings file that holds its hooks ([#4899](https://github.com/carrick-tools/carrick/issues/4899)) ([b9a5521](https://github.com/carrick-tools/carrick/commit/b9a5521db9f51b72d6c9e956e93fb30fe48f74ff))
* **init:** connect Codex to Carrick's MCP server with its own command ([#4901](https://github.com/carrick-tools/carrick/issues/4901)) ([cab49c8](https://github.com/carrick-tools/carrick/commit/cab49c8c9e96b6e24ce672e16e44fb97999b7bbc))
* **init:** connect Devin Desktop and Antigravity to the MCP server ([#5258](https://github.com/carrick-tools/carrick/issues/5258)) ([a246c26](https://github.com/carrick-tools/carrick/commit/a246c263a7417221dfd75c564486a06f8bad4332))
* **init:** keep init's own files out of git in a single repo ([#4888](https://github.com/carrick-tools/carrick/issues/4888)) ([b78881e](https://github.com/carrick-tools/carrick/commit/b78881e43b5864c3453e9f313d668d42cc240716))
* **init:** one line in AGENTS.md and CLAUDE.md, the rules in .carrick/RULES.md ([#5064](https://github.com/carrick-tools/carrick/issues/5064)) ([7200b40](https://github.com/carrick-tools/carrick/commit/7200b4016f913e63b0adbd79f79d52507e5ff948))
* **init:** set up only the coding agent this developer uses, and say what init writes, hides and allows ([#4984](https://github.com/carrick-tools/carrick/issues/4984)) ([e3da910](https://github.com/carrick-tools/carrick/commit/e3da91037efbaf96c249fe55ca8e8941c00b880d))
* **lister:** mark abstract construct signatures ([#4626](https://github.com/carrick-tools/carrick/issues/4626)) ([d1e7160](https://github.com/carrick-tools/carrick/commit/d1e71604e66641a006f27f9b075103ca7c6fd27a))
* **local-mode:** carrick held-programs prints each service's program init ([#4494](https://github.com/carrick-tools/carrick/issues/4494)) ([68ac82e](https://github.com/carrick-tools/carrick/commit/68ac82e4008de02549d0e08a144799c323fd8b65))
* **local-mode:** held-compiler daemon lifecycle (part 3 T5a) ([#4508](https://github.com/carrick-tools/carrick/issues/4508)) ([b4494e8](https://github.com/carrick-tools/carrick/commit/b4494e8b28f67f9d57ea6f4a6c080dc5267eec5b))
* **local-mode:** held-compiler request path (part 3 T5b) ([#4518](https://github.com/carrick-tools/carrick/issues/4518)) ([bd6f420](https://github.com/carrick-tools/carrick/commit/bd6f42083a86d0d40f2a59556d93233d1ab70b1f))
* **local-mode:** part 2 does not repeat a part-3 line (part 3 T7) ([#4557](https://github.com/carrick-tools/carrick/issues/4557)) ([6f026bc](https://github.com/carrick-tools/carrick/commit/6f026bc64033220335577663d6d3f092bab0cbe3))
* **local-mode:** the held compiler's line in the post-edit hook (part 3 T6) ([#4522](https://github.com/carrick-tools/carrick/issues/4522)) ([bde9f21](https://github.com/carrick-tools/carrick/commit/bde9f2115e08664a24f58230a7dad99b1522e99b))
* **local:** a hosted move rebuilds the local read model in the same run ([#4649](https://github.com/carrick-tools/carrick/issues/4649)) ([0ff143b](https://github.com/carrick-tools/carrick/commit/0ff143b226e269b3e973f4306f57d27f89b1a3a9))
* **lsp:** callers lens for functions and types used from other services ([#5226](https://github.com/carrick-tools/carrick/issues/5226)) ([1b635b0](https://github.com/carrick-tools/carrick/commit/1b635b040d45e7b2a39fc1cca3233216e266032f))
* **lsp:** the editor shows the compiler engine's break on save ([#878](https://github.com/carrick-tools/carrick/issues/878)) ([#5232](https://github.com/carrick-tools/carrick/issues/5232)) ([b107d69](https://github.com/carrick-tools/carrick/commit/b107d69ee77004416a1687fe3e408b65db505b4f))
* **matched-pass:** keep a type the change cannot reach ([#5358](https://github.com/carrick-tools/carrick/issues/5358)) ([daba813](https://github.com/carrick-tools/carrick/commit/daba81303a800830ec586fea54c2d6871e801abe))
* **matched-pass:** type each end of a carrick.matched/2 record (T-S1) ([#5057](https://github.com/carrick-tools/carrick/issues/5057)) ([54027a6](https://github.com/carrick-tools/carrick/commit/54027a6b2d0212a057c1eb678f262bd728525c1d))
* **matched:** the type stage and judge read a GraphQL field pair (SB4-1a) ([#5007](https://github.com/carrick-tools/carrick/issues/5007)) ([1589689](https://github.com/carrick-tools/carrick/commit/15896898c758443875d4b543da55324b8bddea04))
* **match:** one ranker for which indexed function a new function looks like ([#3490](https://github.com/carrick-tools/carrick/issues/3490) T1) ([#4351](https://github.com/carrick-tools/carrick/issues/4351)) ([d9f10e9](https://github.com/carrick-tools/carrick/commit/d9f10e955fb60b37e3dda6c2bb9060046869e09f))
* **match:** wasm SimilarRanker for find_similar ([#3490](https://github.com/carrick-tools/carrick/issues/3490) T5) ([#4424](https://github.com/carrick-tools/carrick/issues/4424)) ([cc6b809](https://github.com/carrick-tools/carrick/commit/cc6b809f5d97d7aad0182f38deff9f84c5c9aa50))
* **model_carry:** carry an edited file's GraphQL, pub/sub and dispatch rows ([#4713](https://github.com/carrick-tools/carrick/issues/4713)) ([af33a43](https://github.com/carrick-tools/carrick/commit/af33a43eca3c1b6849136aa73a976cb3fae1b1b6))
* **npm:** chain line (Edit and Read) names every other-service caller with its expected type ([#5044](https://github.com/carrick-tools/carrick/issues/5044)) ([a03c20c](https://github.com/carrick-tools/carrick/commit/a03c20c1e58aff8e2d0af69c7efb3ea6fe0f9484))
* **npm:** edit-time fact lines show possible pairs a model found ([#4990](https://github.com/carrick-tools/carrick/issues/4990)) ([c496f79](https://github.com/carrick-tools/carrick/commit/c496f7968c2dd539c92c0b31947e897bc82e25de))
* **npm:** send daily hook usage counts after a one-time notice ([#5084](https://github.com/carrick-tools/carrick/issues/5084)) ([63fea6f](https://github.com/carrick-tools/carrick/commit/63fea6f79f0a4b924d2e949da3bce3dcfccae003))
* **pr-check:** a PR run takes main's saved implementations answers for calls its change cannot move ([#5417](https://github.com/carrick-tools/carrick/issues/5417)) ([f6b3948](https://github.com/carrick-tools/carrick/commit/f6b3948cb1f48b1b45e2b8d5db83f218ff991cba))
* **pr-check:** a PR run takes main's saved library verdicts and asks no definitions for carried aliases ([#5426](https://github.com/carrick-tools/carrick/issues/5426)) ([e808fc5](https://github.com/carrick-tools/carrick/commit/e808fc521498fa5a22f9c8e7afc891ea64f9ed94))
* **pr-result:** count edited-file rows a no-model carry did not carry (carrick[#4768](https://github.com/carrick-tools/carrick/issues/4768)) ([#4787](https://github.com/carrick-tools/carrick/issues/4787)) ([a41d0d6](https://github.com/carrick-tools/carrick/commit/a41d0d6ed433fc15966a8e52f616e44e26b5c8a9))
* **reach:** a changed JSON module reaches its importers instead of going whole ([#5377](https://github.com/carrick-tools/carrick/issues/5377)) ([1d6ded4](https://github.com/carrick-tools/carrick/commit/1d6ded4a2992ee8184027d047e81541f9b15db62))
* **reach:** write the per-service reach line at info, with where a repo input moved ([#5400](https://github.com/carrick-tools/carrick/issues/5400)) ([e470d7d](https://github.com/carrick-tools/carrick/commit/e470d7d0a4eb01716b77b9d0e52a9b602c46539f))
* **recheck:** one "this service's copy is current" rule for both checks ([#4634](https://github.com/carrick-tools/carrick/issues/4634)) ([02ae5c2](https://github.com/carrick-tools/carrick/commit/02ae5c2050c93566ae8616f4d96875dd0d3de0ae))
* **release:** ship the type reasons list with the pinned matcher ([#4231](https://github.com/carrick-tools/carrick/issues/4231) T2b) ([#4317](https://github.com/carrick-tools/carrick/issues/4317)) ([e72406c](https://github.com/carrick-tools/carrick/commit/e72406c9353e8485a8ebe95ebd6deff892fc0f0f))
* **request_summary:** a callback an in-repo runner runs is named at the run or the handing call ([#5317](https://github.com/carrick-tools/carrick/issues/5317)) ([b74c794](https://github.com/carrick-tools/carrick/commit/b74c794e05f40d5e5dee2e29d2c7323ec0d464ae))
* **request-summary:** the instance walk keeps own-factory calls (QW-2a) ([#4579](https://github.com/carrick-tools/carrick/issues/4579)) ([6e31c24](https://github.com/carrick-tools/carrick/commit/6e31c24dd20d3020aa0b4cde364dfcfe56c2d684))
* save non-budget unchecked library checks as label_unchecked ([#4162](https://github.com/carrick-tools/carrick/issues/4162)) ([#4169](https://github.com/carrick-tools/carrick/issues/4169)) ([4934ee9](https://github.com/carrick-tools/carrick/commit/4934ee93d926e0084a61af26d79e15eea165b12a))
* **scan:** a client made on an env base the repo serves makes that base internal ([#4846](https://github.com/carrick-tools/carrick/issues/4846)) ([8ad1135](https://github.com/carrick-tools/carrick/commit/8ad113523d938afb6661f7e167a6f3742f9f6d5f))
* **scan:** count rows an edited file did not carry, per reason ([#4749](https://github.com/carrick-tools/carrick/issues/4749)) ([#4765](https://github.com/carrick-tools/carrick/issues/4765)) ([2364e48](https://github.com/carrick-tools/carrick/commit/2364e48610a991da3e5fbb5ddf3c19d3ae1ef51b))
* **scan:** fill a carried service from its stored walk rows (K-S2, stacked on [#5382](https://github.com/carrick-tools/carrick/issues/5382)) ([#5427](https://github.com/carrick-tools/carrick/issues/5427)) ([1b045a0](https://github.com/carrick-tools/carrick/commit/1b045a03b83994bc7607677e12bf420e7c573554))
* **scanner:** a key read off a loop head over a stated list of objects is each element's ([#4266](https://github.com/carrick-tools/carrick/issues/4266)) ([#4323](https://github.com/carrick-tools/carrick/issues/4323)) ([a298624](https://github.com/carrick-tools/carrick/commit/a29862466a4433d57486111a948f95d1664bd3e3))
* **scanner:** a producer entry stores each value its answer read ([#4244](https://github.com/carrick-tools/carrick/issues/4244) T3b) ([#4342](https://github.com/carrick-tools/carrick/issues/4342)) ([571177c](https://github.com/carrick-tools/carrick/commit/571177c22bae86611454f78d6df6e137f32a6a2d))
* **scanner:** a route registered in a loop over a stated list is one route per element ([#2093](https://github.com/carrick-tools/carrick/issues/2093) T1) ([#4251](https://github.com/carrick-tools/carrick/issues/4251)) ([acb866d](https://github.com/carrick-tools/carrick/commit/acb866d838e7d05a5a3f67cac3aa6555fad3ae1f))
* **scanner:** a socket event in a loop over a stated list is one row per element ([#4245](https://github.com/carrick-tools/carrick/issues/4245), socket half) ([#4326](https://github.com/carrick-tools/carrick/issues/4326)) ([b3d0183](https://github.com/carrick-tools/carrick/commit/b3d0183e51075fa6b5dd68a3b5fd84a0ce7d64c6))
* **scanner:** decide which files a change reaches once per re-read service, on push runs too ([#5353](https://github.com/carrick-tools/carrick/issues/5353)) ([4eb7fbb](https://github.com/carrick-tools/carrick/commit/4eb7fbb794516d5c5a832e0add5a47cc1960869f))
* **scanner:** empty similar list when the best row scores under 0.30 ([#4551](https://github.com/carrick-tools/carrick/issues/4551)) ([f2f1b26](https://github.com/carrick-tools/carrick/commit/f2f1b26c1034ae3cce883801d6a166037d79859b))
* **scanner:** keep position rows for the cloud runner when it asks (L8) ([#5004](https://github.com/carrick-tools/carrick/issues/5004)) ([ec5c9e5](https://github.com/carrick-tools/carrick/commit/ec5c9e5eebfd6dfeb51a3f9059f39b50314ab067))
* **scanner:** one pass stores the declared home of every type entry ([#2148](https://github.com/carrick-tools/carrick/issues/2148) H2) ([#4385](https://github.com/carrick-tools/carrick/issues/4385)) ([cf60ac2](https://github.com/carrick-tools/carrick/commit/cf60ac22a7ad29cc3ae041bab8737c97145c377d))
* **scanner:** save a call made through a listed client into a never-asked package as package_unmatched ([#4839](https://github.com/carrick-tools/carrick/issues/4839)) ([ab0cfc6](https://github.com/carrick-tools/carrick/commit/ab0cfc6e7e8a1f8edc3a9c2ea4b846266badbd27))
* **scanner:** save handler_not_located on a GraphQL root field no reader places ([#3989](https://github.com/carrick-tools/carrick/issues/3989)) ([#4168](https://github.com/carrick-tools/carrick/issues/4168)) ([b5de43a](https://github.com/carrick-tools/carrick/commit/b5de43a1499b140e79767d56f26c2e103ffcb899))
* **scanner:** say where a re-read service's time goes ([#5371](https://github.com/carrick-tools/carrick/issues/5371)) ([3eff706](https://github.com/carrick-tools/carrick/commit/3eff706ddbb0044ec77be6fd8f68c0ef3a880352))
* **scanner:** skip minified files before the scan reads them ([#5178](https://github.com/carrick-tools/carrick/issues/5178)) ([c840050](https://github.com/carrick-tools/carrick/commit/c840050994af865e5841cb19c76a0b8a61ba80b2))
* **scanner:** state functions served one per folder as fact rows (named-function P1) ([#4829](https://github.com/carrick-tools/carrick/issues/4829)) ([cf6c332](https://github.com/carrick-tools/carrick/commit/cf6c33273c3cce103ff3f77acb6df3f34142c8c6))
* **scanner:** the engine pass over a model's pairs (__matched-pass) ([#4986](https://github.com/carrick-tools/carrick/issues/4986)) ([d46b627](https://github.com/carrick-tools/carrick/commit/d46b627557a4abd5a82c51c9d75045c85b7318a4))
* **scanner:** the text reader reads block and nested locals ([#3794](https://github.com/carrick-tools/carrick/issues/3794) T2) ([#3835](https://github.com/carrick-tools/carrick/issues/3835)) ([aa6f3df](https://github.com/carrick-tools/carrick/commit/aa6f3df10bb08afc547350d44642f000c59624a9))
* **scanner:** the value readers read block entries and functions declared in a body ([#3794](https://github.com/carrick-tools/carrick/issues/3794) T3) ([#3837](https://github.com/carrick-tools/carrick/issues/3837)) ([6061b1f](https://github.com/carrick-tools/carrick/commit/6061b1f08640a4e8de68c5d0b90322766c4b75df))
* **sidecar:** compiler engine takes a diff's changed files on a built program ([#5420](https://github.com/carrick-tools/carrick/issues/5420)) ([842771d](https://github.com/carrick-tools/carrick/commit/842771dac58f28981398adbce2d7a6aeaa21f4f5))
* **sidecar:** log capture stages and the type stage's split at info level ([#5351](https://github.com/carrick-tools/carrick/issues/5351)) ([46e9781](https://github.com/carrick-tools/carrick/commit/46e9781edfffa091536fff213acd03405941a7b1))
* **sidecar:** one list of type reasons, read by the engine and Rust (carrick[#4231](https://github.com/carrick-tools/carrick/issues/4231)) ([#4313](https://github.com/carrick-tools/carrick/issues/4313)) ([6a24210](https://github.com/carrick-tools/carrick/commit/6a24210f74fda3da45c0c819886e6dd0058948a3))
* **sidecar:** position_rows program_files (walk P4 part 1) ([#5449](https://github.com/carrick-tools/carrick/issues/5449)) ([d886802](https://github.com/carrick-tools/carrick/commit/d886802a5ff8146e2ab16c2231fd44e208dbe73e))
* **sidecar:** publish the request rules as declarations beside the message rules ([#5286](https://github.com/carrick-tools/carrick/issues/5286)) ([6d0e13b](https://github.com/carrick-tools/carrick/commit/6d0e13bcc0d1f18ff70f40db770ba6ab2bc46595)), closes [#5284](https://github.com/carrick-tools/carrick/issues/5284)
* **sidecar:** type stage and judge over a given list of call-to-server pairs ([#4977](https://github.com/carrick-tools/carrick/issues/4977)) ([129157b](https://github.com/carrick-tools/carrick/commit/129157be66f735605066ad5ac17bead4c9931596))
* **sidecar:** word a sent type wider than the expected one (open leaf note) ([#4685](https://github.com/carrick-tools/carrick/issues/4685)) ([#4692](https://github.com/carrick-tools/carrick/issues/4692)) ([3e7e2dd](https://github.com/carrick-tools/carrick/commit/3e7e2dd1718975205a4dc065383aa2a47805577f))
* **sidecar:** write the shadow in process under CARRICK_TYPE_ENGINE=tsrs ([#5429](https://github.com/carrick-tools/carrick/issues/5429)) ([2ae45c1](https://github.com/carrick-tools/carrick/commit/2ae45c15daf698ca778fc7ae469f59befba2785e))
* **skills:** census v2 and the carrick-audit task skill ([#4822](https://github.com/carrick-tools/carrick/issues/4822)) ([41774f7](https://github.com/carrick-tools/carrick/commit/41774f74a042014091d26eca1c4cc60bcff7f180))
* **skills:** drift proves in source whether a difference can break; census looks up every endpoint's callers ([#5130](https://github.com/carrick-tools/carrick/issues/5130)) ([23a31c5](https://github.com/carrick-tools/carrick/commit/23a31c580959b04620d3fe418a0bf48f453fac6d))
* **skills:** make carrick-audit a full audit that states its cost first ([#5127](https://github.com/carrick-tools/carrick/issues/5127)) ([c72d3b9](https://github.com/carrick-tools/carrick/commit/c72d3b95e88c8cf6f05c4bef9c3d9cc50e51498c))
* **skills:** the whole-project duplicate ask loads carrick-audit; reuse keeps the targeted check ([#5132](https://github.com/carrick-tools/carrick/issues/5132)) ([7f1f801](https://github.com/carrick-tools/carrick/commit/7f1f801d1da1e247a7af014cf35f52730f3d517e))
* **types:** the compiler engine names the nodes each answer read ([#4244](https://github.com/carrick-tools/carrick/issues/4244) T3a) ([#4302](https://github.com/carrick-tools/carrick/issues/4302)) ([d8a32f3](https://github.com/carrick-tools/carrick/commit/d8a32f37dc0ce0e8c75b710bc64b222be8abdd3c))


### Bug Fixes

* "called from N other files" counts calls written at the top of a file or in a callback ([#5050](https://github.com/carrick-tools/carrick/issues/5050)) ([988391b](https://github.com/carrick-tools/carrick/commit/988391b7843ffdeccbc36a316e9b8cbcb3c2c6eb)), closes [#5041](https://github.com/carrick-tools/carrick/issues/5041)
* a .carrick folder with no index is not a workspace, and the Deno read writes nothing into a service folder ([#5028](https://github.com/carrick-tools/carrick/issues/5028)) ([ef06eb8](https://github.com/carrick-tools/carrick/commit/ef06eb89bfb64e62113da666662a3102d16a1c9b))
* a checkout whose folder name differs from the repo's gets its compiler engine and fact lines (origin match) ([#5027](https://github.com/carrick-tools/carrick/issues/5027)) ([f1ed11d](https://github.com/carrick-tools/carrick/commit/f1ed11de3be2872bbf9bf0d4690a0ab945149293))
* a closed options literal below the deciding call states the body key unwritten ([#4294](https://github.com/carrick-tools/carrick/issues/4294)) ([#4332](https://github.com/carrick-tools/carrick/issues/4332)) ([ea19630](https://github.com/carrick-tools/carrick/commit/ea1963088f6d7de9fb2cbea9a6ac786e833a9a47))
* a failed main side counts the removals it could not check ([#4292](https://github.com/carrick-tools/carrick/issues/4292) T3) ([#4353](https://github.com/carrick-tools/carrick/issues/4353)) ([65c4579](https://github.com/carrick-tools/carrick/commit/65c4579f7292dd18d3d67b989208bd49fec436fa))
* a file in a git worktree is never judged by the main checkout's compiler engine, and the session is told once ([#5040](https://github.com/carrick-tools/carrick/issues/5040)) ([b28495b](https://github.com/carrick-tools/carrick/commit/b28495b40035d280e15299b2d014443926b8d537))
* a key carried through a parameter its function writes onto is not stated unwritten ([#4329](https://github.com/carrick-tools/carrick/issues/4329)) ([9aadf47](https://github.com/carrick-tools/carrick/commit/9aadf474b369b4116c935c422e6e85e8c0b3c875))
* a re-check names a stale service only when it pairs with or reads the edited file ([#5061](https://github.com/carrick-tools/carrick/issues/5061)) ([775f80b](https://github.com/carrick-tools/carrick/commit/775f80bc8475be05f6056da9b51f20dbfa5f8964))
* a re-check started in a git worktree records its budget miss under that worktree, not the main checkout ([#5049](https://github.com/carrick-tools/carrick/issues/5049)) ([1401c88](https://github.com/carrick-tools/carrick/commit/1401c88a04c410402982d1b06de734b88e9389e0))
* a route the model names at a factory call stands at the registration on its line ([#4271](https://github.com/carrick-tools/carrick/issues/4271)) ([#4316](https://github.com/carrick-tools/carrick/issues/4316)) ([54a0964](https://github.com/carrick-tools/carrick/commit/54a0964db516f2ddc03df02921942b6b13919421))
* a walk that wrote no rows is stated on the boundary ([#4247](https://github.com/carrick-tools/carrick/issues/4247)) ([#4267](https://github.com/carrick-tools/carrick/issues/4267)) ([1ab9572](https://github.com/carrick-tools/carrick/commit/1ab957281c0b2a05d2fce015169c5a76d7da8fd6))
* an edit made while the compiler engine starts is checked once it is ready ([#5031](https://github.com/carrick-tools/carrick/issues/5031)) ([a503a1d](https://github.com/carrick-tools/carrick/commit/a503a1d498520fe8f61380fd6a778cb0c61acbdd))
* boundary unread and model lines say what the count is ([#5025](https://github.com/carrick-tools/carrick/issues/5025)) ([01bfb9c](https://github.com/carrick-tools/carrick/commit/01bfb9cd1b71aec86d6f5f73040af3b45f94baa6))
* **call-graph:** a call through an unproven value is a possible caller ([#5372](https://github.com/carrick-tools/carrick/issues/5372)) ([96f2f63](https://github.com/carrick-tools/carrick/commit/96f2f639620884ed42bb84ebde516a08981e3c0c))
* **call-through:** settle the fact through-row with the call-through walk ([#4078](https://github.com/carrick-tools/carrick/issues/4078)) ([#4087](https://github.com/carrick-tools/carrick/issues/4087)) ([d19beef](https://github.com/carrick-tools/carrick/commit/d19beefc30fc4bb625eb83c365549687ee80a772))
* callers of a removed param route held by a literal sibling are a lost pairing ([#4303](https://github.com/carrick-tools/carrick/issues/4303)) ([c6d22cc](https://github.com/carrick-tools/carrick/commit/c6d22ccc322b2803aa09703eee23dfc07820eca8))
* **capture:** import a printed package type from its bare specifier ([#1855](https://github.com/carrick-tools/carrick/issues/1855)) ([#4666](https://github.com/carrick-tools/carrick/issues/4666)) ([856e4bb](https://github.com/carrick-tools/carrick/commit/856e4bb59cedddff01f404bc75e48b98cf560376))
* carrick init downloads the fact file, and a file read before it lands gets its fact lines at the next hook ([#5058](https://github.com/carrick-tools/carrick/issues/5058)) ([a9c1300](https://github.com/carrick-tools/carrick/commit/a9c1300610066efffba45cee00895f123d618882))
* **change_scope:** a carried service takes HEAD's manifest projection ([#5335](https://github.com/carrick-tools/carrick/issues/5335)) ([ece0a91](https://github.com/carrick-tools/carrick/commit/ece0a91286ff55fb3d25067e0545c220f125fdfa))
* **change_scope:** an uploading run writes every carried service at HEAD ([#5338](https://github.com/carrick-tools/carrick/issues/5338)) ([5b2c745](https://github.com/carrick-tools/carrick/commit/5b2c7452a49cd4c6842b4b47ba5c4f36f8f28399))
* **change-scope:** a missing alias target names only the paths its mapping probed ([#5346](https://github.com/carrick-tools/carrick/issues/5346)) ([d74231b](https://github.com/carrick-tools/carrick/commit/d74231b4e167f974f537680f931dc9a1688b7a07))
* **change-scope:** the root path resolves to the empty relative path ([#4569](https://github.com/carrick-tools/carrick/issues/4569)) ([#4577](https://github.com/carrick-tools/carrick/issues/4577)) ([4099bfe](https://github.com/carrick-tools/carrick/commit/4099bfea3170a634711a0ea64e6adf256f2fcb47))
* **check:** a library mark on a carried service no longer refuses the re-check ([#4811](https://github.com/carrick-tools/carrick/issues/4811)) ([04935be](https://github.com/carrick-tools/carrick/commit/04935becb556bdb96643f22f02808cefd39a0a13))
* **check:** an edit in a repo below its git top is read by its service ([#4390](https://github.com/carrick-tools/carrick/issues/4390)) ([#4407](https://github.com/carrick-tools/carrick/issues/4407)) ([ae4c828](https://github.com/carrick-tools/carrick/commit/ae4c828ca0c87d7ad4d1927e1828c669677b5867))
* **check:** an edited file in no service's directory is re-checked for the services that read it ([#4412](https://github.com/carrick-tools/carrick/issues/4412)) ([#4432](https://github.com/carrick-tools/carrick/issues/4432)) ([aeec991](https://github.com/carrick-tools/carrick/commit/aeec99127ed57b6f8c9ec7f49adeb7f1009d533b))
* **check:** check --changed checks a changed file in no service's roots that a service imports ([#4412](https://github.com/carrick-tools/carrick/issues/4412) T2) ([#4448](https://github.com/carrick-tools/carrick/issues/4448)) ([4f69af2](https://github.com/carrick-tools/carrick/commit/4f69af2a40be88cfcc1f791e1642f2bc92fcdc2f))
* **check:** name the calls an edit strands when a served operation changes name ([#5374](https://github.com/carrick-tools/carrick/issues/5374)) ([66e16db](https://github.com/carrick-tools/carrick/commit/66e16db1ee964419405fd8989a3057a57a6dee0b))
* **check:** read the matched answer's repo as the index's bare name ([#5005](https://github.com/carrick-tools/carrick/issues/5005)) ([605e228](https://github.com/carrick-tools/carrick/commit/605e2283404851ac3c139edc1cecadd3966dd65d))
* **check:** the edit probe never walks every service's imports ([#4034](https://github.com/carrick-tools/carrick/issues/4034)) ([#4392](https://github.com/carrick-tools/carrick/issues/4392)) ([7479437](https://github.com/carrick-tools/carrick/commit/74794379076791a1915c9a6723c2dbde446f787a))
* **cli:** a finished index run no longer points at a command the CLI does not offer ([#5095](https://github.com/carrick-tools/carrick/issues/5095)) ([168f010](https://github.com/carrick-tools/carrick/commit/168f0107aebd4c385931ee036771197de0e847bb))
* **compiler engine:** a call on an array or a promise is no route registration ([#4379](https://github.com/carrick-tools/carrick/issues/4379)) ([#4394](https://github.com/carrick-tools/carrick/issues/4394)) ([7b370bf](https://github.com/carrick-tools/carrick/commit/7b370bfa565fe6c411e2d19b3be960e38feb0339))
* **compiler engine:** a held tsrs engine frees its recipes and facade objects and restarts at its build cap ([#5443](https://github.com/carrick-tools/carrick/issues/5443)) ([fa2905d](https://github.com/carrick-tools/carrick/commit/fa2905d2475510a22924e62fc4f2f31966de4be7))
* **compiler engine:** a line-only ask reads the registration its route path names ([#4381](https://github.com/carrick-tools/carrick/issues/4381)) ([#4393](https://github.com/carrick-tools/carrick/issues/4393)) ([6db4bcb](https://github.com/carrick-tools/carrick/commit/6db4bcb54d685605df4ce183ee7eea33d453fbc8))
* **compiler engine:** a span at a registration reads its handler, never the call or its arguments ([#4080](https://github.com/carrick-tools/carrick/issues/4080)) ([#4276](https://github.com/carrick-tools/carrick/issues/4276)) ([7a43640](https://github.com/carrick-tools/carrick/commit/7a4364077a94143e6d49ddf45c04c881b2af61cc))
* **compiler engine:** a warmed capture's process answers the definitions that read its stub ([#5422](https://github.com/carrick-tools/carrick/issues/5422)) ([#5432](https://github.com/carrick-tools/carrick/issues/5432)) ([7d00e8b](https://github.com/carrick-tools/carrick/commit/7d00e8b839f4c2ea059fa6234e1f5d0871aa3642))
* **compiler engine:** an RPC procedure's wire form is unknown until its transformer is ([#4402](https://github.com/carrick-tools/carrick/issues/4402)) ([#4487](https://github.com/carrick-tools/carrick/issues/4487)) ([6a6c8b8](https://github.com/carrick-tools/carrick/commit/6a6c8b8b28e5008e81ad446c1b4a3c8384a86838))
* **compiler engine:** store an HTTP payload's sending side in JSON wire form ([#4280](https://github.com/carrick-tools/carrick/issues/4280)) ([d153b7a](https://github.com/carrick-tools/carrick/commit/d153b7a8b955f8784fd4b9c48a6a1332e2246bb1))
* **compiler engine:** tsrs lists inherited members and reads DOM text as TypeScript 6 does ([#5436](https://github.com/carrick-tools/carrick/issues/5436)) ([#5450](https://github.com/carrick-tools/carrick/issues/5450)) ([dbff7ea](https://github.com/carrick-tools/carrick/commit/dbff7ea73fc4dc3cfe096b67047326eb94629329))
* **compiler engine:** verify an of-make on its instance receiver (T1, [#3534](https://github.com/carrick-tools/carrick/issues/3534)) ([#4512](https://github.com/carrick-tools/carrick/issues/4512)) ([9de3a79](https://github.com/carrick-tools/carrick/commit/9de3a79d840fc86f256a9ade44830735c840690f))
* **decided-sites:** a socket receive whose label states no handler reads it from the call ([#4740](https://github.com/carrick-tools/carrick/issues/4740)) ([4dec240](https://github.com/carrick-tools/carrick/commit/4dec2409fb0aee3a95a3a941c274820b4f926fbc))
* **decided-sites:** maker-bound names read through the resolver's caller chain (B10-2c1) ([#4571](https://github.com/carrick-tools/carrick/issues/4571)) ([4d8e709](https://github.com/carrick-tools/carrick/commit/4d8e709999315cd5eb1072f870c6ce57855e7ab1))
* **decided-sites:** the site path's name walk reads the resolver's pieces (B10-2b) ([#4582](https://github.com/carrick-tools/carrick/issues/4582)) ([2105c57](https://github.com/carrick-tools/carrick/commit/2105c57b245f93870ef70ef2782fed4a2ff2eba5))
* **derive:** a workspace nested below the repo root adds its members as services ([#4967](https://github.com/carrick-tools/carrick/issues/4967)) ([2defa96](https://github.com/carrick-tools/carrick/commit/2defa9673bfd2f51806a0965d08f49f86cec1572))
* **discovery:** a call whose op check came back unchecked says unanswered ([#4473](https://github.com/carrick-tools/carrick/issues/4473)) ([#4490](https://github.com/carrick-tools/carrick/issues/4490)) ([e736781](https://github.com/carrick-tools/carrick/commit/e736781ce05b149f01d4158ed2f946efc986dc70))
* **discovery:** a stop in a sibling's function beside an end is saved at the call ([#4474](https://github.com/carrick-tools/carrick/issues/4474)) ([#4504](https://github.com/carrick-tools/carrick/issues/4504)) ([34db18f](https://github.com/carrick-tools/carrick/commit/34db18f4cb7365559fdc1ced7460ab141c32dcb7))
* **discovery:** ask the verifier about a labelled member a re-exported class lands in ([#4882](https://github.com/carrick-tools/carrick/issues/4882)) ([66c768d](https://github.com/carrick-tools/carrick/commit/66c768da3aa8ebcb101f1b0a91932f4f801003b6))
* **discovery:** bound one top-level builder read at 50,000 steps ([#3766](https://github.com/carrick-tools/carrick/issues/3766)) ([#4813](https://github.com/carrick-tools/carrick/issues/4813)) ([a0008ef](https://github.com/carrick-tools/carrick/commit/a0008efb69bd89beeba49b53f334a169525894ff))
* **editor:** last-check list marks broken routes, reason on its own line, repeats counted ([#5296](https://github.com/carrick-tools/carrick/issues/5296)) ([56caca8](https://github.com/carrick-tools/carrick/commit/56caca828a5cee0f0ed811113fde676bb7701125))
* **editor:** no index row outside the workspace; picker placeholder is the lens title ([#5244](https://github.com/carrick-tools/carrick/issues/5244)) ([2f5bb2d](https://github.com/carrick-tools/carrick/commit/2f5bb2df9a8b64102d9545a5659dae9cfac5216c))
* **editor:** one diagnostics channel per client; relative paths in the callers picker ([#5269](https://github.com/carrick-tools/carrick/issues/5269)) ([82e09b5](https://github.com/carrick-tools/carrick/commit/82e09b548871a0c0b9c46b37faea1bd420ad425e))
* **engine:** a death at the capture keeps a typed stored index too ([#4145](https://github.com/carrick-tools/carrick/issues/4145)) ([#4817](https://github.com/carrick-tools/carrick/issues/4817)) ([2993c0d](https://github.com/carrick-tools/carrick/commit/2993c0dc4aaeac45607d19d77ad26d12222dfcbe))
* **engine:** a root abstain reason makes a manifest entry unknown ([#4307](https://github.com/carrick-tools/carrick/issues/4307)) ([83c9e57](https://github.com/carrick-tools/carrick/commit/83c9e57439c6e98eb4bf75dbc52b9c17369830fb))
* **engine:** exit only after stdout has drained ([#4683](https://github.com/carrick-tools/carrick/issues/4683)) ([d4c0261](https://github.com/carrick-tools/carrick/commit/d4c026107b92e7bf6cc2e840e5304d9045088702))
* **engine:** never retry a service that owes only limit-refused descriptions ([#5383](https://github.com/carrick-tools/carrick/issues/5383)) ([db38a10](https://github.com/carrick-tools/carrick/commit/db38a107a076169b56af8d465efdb0dbad8e9045)), closes [#2558](https://github.com/carrick-tools/carrick/issues/2558)
* **engine:** rewrite module paths before the 320-character cut in row type text ([#5467](https://github.com/carrick-tools/carrick/issues/5467)) ([#5468](https://github.com/carrick-tools/carrick/issues/5468)) ([90506c9](https://github.com/carrick-tools/carrick/commit/90506c9336d3a3cf510ca4c1ffbaea2e47105f23))
* **engine:** stamp the compiler engine build and refuse a stale one in a checkout ([#4141](https://github.com/carrick-tools/carrick/issues/4141)) ([0c529be](https://github.com/carrick-tools/carrick/commit/0c529befe4f273dae2bf6cc8179d46052e59d3cf))
* **engine:** the analysis's own library store ask runs on a task of its own ([#4810](https://github.com/carrick-tools/carrick/issues/4810)) ([#4815](https://github.com/carrick-tools/carrick/issues/4815)) ([118b752](https://github.com/carrick-tools/carrick/commit/118b752b16bc77fbd7beb5516fe035136383fbd4))
* **engine:** time the whole program build in the program built in line ([#5378](https://github.com/carrick-tools/carrick/issues/5378)) ([585f7c5](https://github.com/carrick-tools/carrick/commit/585f7c583000fce018996e23de3ed46d7c209147))
* **event-bus:** a pub/sub site the bus pass and the model both report is a stated row ([#4754](https://github.com/carrick-tools/carrick/issues/4754)) ([0b576df](https://github.com/carrick-tools/carrick/commit/0b576df3a739e2274b8cd7578cec0199b8cbce33))
* **facts:** a folder with repos in two projects keeps the fact lines of its main project ([#5182](https://github.com/carrick-tools/carrick/issues/5182)) ([1157db8](https://github.com/carrick-tools/carrick/commit/1157db8ebd8b981967d6e9fd9d981c31a76cd7a1))
* **facts:** a repo of several services is mapped by the refresh ([#4455](https://github.com/carrick-tools/carrick/issues/4455)) ([#4457](https://github.com/carrick-tools/carrick/issues/4457)) ([56b459d](https://github.com/carrick-tools/carrick/commit/56b459d67f5cbe3e9e03f39a86d577bad19f9d42))
* **facts:** an edit that changes only comment or blank lines touches nothing ([#5177](https://github.com/carrick-tools/carrick/issues/5177)) ([689c176](https://github.com/carrick-tools/carrick/commit/689c176c80b8bec71690db7a6f1e619648c5ed1a)), closes [#5173](https://github.com/carrick-tools/carrick/issues/5173)
* **formatter:** the delta flags a removal from marked rows only ([#4292](https://github.com/carrick-tools/carrick/issues/4292) T2) ([#4352](https://github.com/carrick-tools/carrick/issues/4352)) ([f904f6a](https://github.com/carrick-tools/carrick/commit/f904f6a18e7e872d02af95690df6b2aefec3c402))
* **graphql:** a break the PR's own schema diff proves is introduced, not main_types_unjudged ([#4682](https://github.com/carrick-tools/carrick/issues/4682)) ([97c50bb](https://github.com/carrick-tools/carrick/commit/97c50bbd5896b920e3ab1e9e8ce82fdf5ccb93f0)), closes [#4670](https://github.com/carrick-tools/carrick/issues/4670)
* **graphql:** a clean tree states unresolved_import and drops operations no call runs (R1, P1) ([#4738](https://github.com/carrick-tools/carrick/issues/4738)) ([fba6022](https://github.com/carrick-tools/carrick/commit/fba6022b1ff19e3c116575fe7da14f434e7413b0))
* **graphql:** an enum read as a type that cannot hold a string is a break ([#4747](https://github.com/carrick-tools/carrick/issues/4747)) ([#4784](https://github.com/carrick-tools/carrick/issues/4784)) ([2e1f17b](https://github.com/carrick-tools/carrick/commit/2e1f17bf4868f87900f6cb8fe768c99dfbf31ef0))
* **graphql:** anchor a placed root field's type at its schema-keyed place ([#4733](https://github.com/carrick-tools/carrick/issues/4733)) ([0933f93](https://github.com/carrick-tools/carrick/commit/0933f93fb762948a1368d68056ccfda65adbc6e8))
* **graphql:** one GraphQL type table per service, read from the producer's root ([#4403](https://github.com/carrick-tools/carrick/issues/4403) T-B1) ([#4447](https://github.com/carrick-tools/carrick/issues/4447)) ([3f66716](https://github.com/carrick-tools/carrick/commit/3f6671690e7fcaf3e6df593de2414e19e8c3463f))
* **graphql:** place a call whose generated document import is absent at the operation its name states ([#4652](https://github.com/carrick-tools/carrick/issues/4652)) ([cfac480](https://github.com/carrick-tools/carrick/commit/cfac480e29cdafe507e8b17155fa788aaa5c99b4))
* **graphql:** serve a committed printed schema the server's code defines ([#5307](https://github.com/carrick-tools/carrick/issues/5307)) ([#5316](https://github.com/carrick-tools/carrick/issues/5316)) ([a8bee78](https://github.com/carrick-tools/carrick/commit/a8bee786b077e6d63a4c026a94b8a3fc1dcae4e2))
* **held:** a break row follows its route when lines are added or removed above it ([#5304](https://github.com/carrick-tools/carrick/issues/5304)) ([1660bbb](https://github.com/carrick-tools/carrick/commit/1660bbb3bc6ad80db7e0800edbd6f56710fc113a))
* **held:** a caller type declared in a file the producer compiles is unarmed shared_home ([#4658](https://github.com/carrick-tools/carrick/issues/4658)) ([#4902](https://github.com/carrick-tools/carrick/issues/4902)) ([36ecfb4](https://github.com/carrick-tools/carrick/commit/36ecfb4bb99590f047d40f882b339111fdf5df50))
* **held:** a check keeps its place and verdict when an edit rewrites the value a route sends ([#5267](https://github.com/carrick-tools/carrick/issues/5267)) ([ee90ea5](https://github.com/carrick-tools/carrick/commit/ee90ea5710f1eff9221e89370091604f81a46085))
* **held:** a compiler break is said once, as the edit's that caused it ([#4728](https://github.com/carrick-tools/carrick/issues/4728)) ([#4895](https://github.com/carrick-tools/carrick/issues/4895)) ([a884b84](https://github.com/carrick-tools/carrick/commit/a884b846bbdbdd6dc6ff70ba491a910c1b109cef)), closes [#4742](https://github.com/carrick-tools/carrick/issues/4742)
* **held:** a service with no compiler gives back its memory slot ([#4889](https://github.com/carrick-tools/carrick/issues/4889)) ([717664c](https://github.com/carrick-tools/carrick/commit/717664c8cb056a1b38f0b1ea45feeb3d070b3c0d))
* **held:** a worktree edit made while its slot waits for main is still checked ([#5137](https://github.com/carrick-tools/carrick/issues/5137)) ([a55f664](https://github.com/carrick-tools/carrick/commit/a55f66425b71ac71c42002adf8264a2f84b8dc69))
* **held:** an ask that finds no daemon starts one and says the check is starting ([#4939](https://github.com/carrick-tools/carrick/issues/4939)) ([#4942](https://github.com/carrick-tools/carrick/issues/4942)) ([d2db6c4](https://github.com/carrick-tools/carrick/commit/d2db6c47d79a68118734d21c5c3cd83c36ef971c))
* **held:** an early break names what this code sends and what the caller expects ([#4688](https://github.com/carrick-tools/carrick/issues/4688)) ([#4725](https://github.com/carrick-tools/carrick/issues/4725)) ([fa26145](https://github.com/carrick-tools/carrick/commit/fa2614527c2317815a3724e6feea4117c502bbd3))
* **held:** an early compiler line says which copy of the other side it read ([#4906](https://github.com/carrick-tools/carrick/issues/4906)) ([b2d2f82](https://github.com/carrick-tools/carrick/commit/b2d2f820a3d9597f510a2602432dee84c45c2fc6))
* **held:** an edit above and below a reply no longer moves its check onto another node ([#5099](https://github.com/carrick-tools/carrick/issues/5099)) ([b1a7071](https://github.com/carrick-tools/carrick/commit/b1a70719704ad959dff66298b1fdf7d5a9120666))
* **held:** arm the early check only under the judge's fit options; no absent-body drop on a response ([#4640](https://github.com/carrick-tools/carrick/issues/4640)) ([40a3ef5](https://github.com/carrick-tools/carrick/commit/40a3ef57d1216ad2fba17e7f9edfd9cc054e5e77))
* **held:** compiler memory rule (D8): budget a quarter of RAM, close above 1.5x settled size ([#4903](https://github.com/carrick-tools/carrick/issues/4903)) ([81ce7ce](https://github.com/carrick-tools/carrick/commit/81ce7ce23ad8307cf34aa606ba6bd446810cb87b))
* **held:** count a GraphQL row kept silent only by the declared fill as not checked ([#4940](https://github.com/carrick-tools/carrick/issues/4940) S1, S2) ([#4955](https://github.com/carrick-tools/carrick/issues/4955)) ([372b156](https://github.com/carrick-tools/carrick/commit/372b156fc4d438ff14e22c2945fe0f6d3ca323df))
* **held:** find_site places a value by its parent slot, not its old text ([#4556](https://github.com/carrick-tools/carrick/issues/4556)) ([#4558](https://github.com/carrick-tools/carrick/issues/4558)) ([fc37ebf](https://github.com/carrick-tools/carrick/commit/fc37ebf07aab3a114fdd8a6c458f9ae4abd30f68))
* **held:** index commit not fetched is said plainly and re-tried without a restart ([#5276](https://github.com/carrick-tools/carrick/issues/5276)) ([ad563df](https://github.com/carrick-tools/carrick/commit/ad563df07889add9340fdb61628228f3fe458d6d))
* **held:** look up the cause of a break for every edit ask ([#5282](https://github.com/carrick-tools/carrick/issues/5282)) ([ca23912](https://github.com/carrick-tools/carrick/commit/ca23912ce2fceb37b40b900d0882c2db0c73180b))
* **held:** no held ask is lost while the daemon is busy ([#5119](https://github.com/carrick-tools/carrick/issues/5119)) ([267ba69](https://github.com/carrick-tools/carrick/commit/267ba6982b4087dba0ac3a643125be7a4039ae94))
* **held:** start the engine on the next turn so the cold answer returns first ([#5014](https://github.com/carrick-tools/carrick/issues/5014)) ([#5015](https://github.com/carrick-tools/carrick/issues/5015)) ([113e57b](https://github.com/carrick-tools/carrick/commit/113e57b8ac7bec7356e0b3a714c0dc87c657d549))
* **held:** the daemon and detached hook children never keep the hook's directory ([#5123](https://github.com/carrick-tools/carrick/issues/5123)) ([991c120](https://github.com/carrick-tools/carrick/commit/991c1206e05365fe3c7474a3fb3dacda9e9d2f8c))
* **held:** the first gate of a main-checkout engine started by an edit reads the index commit's text ([#5052](https://github.com/carrick-tools/carrick/issues/5052)) ([#5233](https://github.com/carrick-tools/carrick/issues/5233)) ([5a54921](https://github.com/carrick-tools/carrick/commit/5a549219b4ffd4a3df7805de4948c4b740d363c1))
* **held:** use a held pull only when it answers the text just sent ([#4890](https://github.com/carrick-tools/carrick/issues/4890)) ([8c3b04e](https://github.com/carrick-tools/carrick/commit/8c3b04e2ffb96c06142374bfe65b836ca5599b5a)), closes [#4884](https://github.com/carrick-tools/carrick/issues/4884)
* **held:** worktree dependency guard ignores main's untracked build output ([#5038](https://github.com/carrick-tools/carrick/issues/5038)) ([#5122](https://github.com/carrick-tools/carrick/issues/5122)) ([4ef3695](https://github.com/carrick-tools/carrick/commit/4ef3695753318b84ee0a19f22c0a2b9e0c23a61f))
* **hook:** a counterpart edited in the session's own worktree holds the stale-copy break ([#5124](https://github.com/carrick-tools/carrick/issues/5124)) ([b0a0518](https://github.com/carrick-tools/carrick/commit/b0a05181d9d2f0c0b20537dda029e872ddeb52ed))
* **hook:** a full re-check that ran nothing never retracts an early break ([#4678](https://github.com/carrick-tools/carrick/issues/4678)) ([607037c](https://github.com/carrick-tools/carrick/commit/607037c9411558251f89bdab6a26692d6e966e2a))
* **hook:** no service re-read or whole-change check from a linked worktree ([#5038](https://github.com/carrick-tools/carrick/issues/5038) T4) ([#5118](https://github.com/carrick-tools/carrick/issues/5118)) ([0c3339c](https://github.com/carrick-tools/carrick/commit/0c3339c01ccd354e170c16c1a77a2363da9112f8))
* **hook:** one hook result never exceeds what the harness passes whole ([#5183](https://github.com/carrick-tools/carrick/issues/5183)) ([199fdee](https://github.com/carrick-tools/carrick/commit/199fdee02879b7cef87bc0cc628c5665cc352f3b))
* **hook:** reuse block speaks only for a function the edit added ([#5125](https://github.com/carrick-tools/carrick/issues/5125)) ([323f06f](https://github.com/carrick-tools/carrick/commit/323f06f6964738806ede315e066fc821080b9c80))
* **hook:** reuse rows print on one line, cut with an ellipsis ([#4416](https://github.com/carrick-tools/carrick/issues/4416)) ([bb1265c](https://github.com/carrick-tools/carrick/commit/bb1265c48e321d90102b74eb468b67bab9f3ef3c))
* **hooks:** a change to both sides of a contract is judged by the whole-change check, not against a stale copy ([#5107](https://github.com/carrick-tools/carrick/issues/5107)) ([3e4b522](https://github.com/carrick-tools/carrick/commit/3e4b5225b3b4dc467747509860fe54cffe812684))
* **hooks:** a sub-agent's edit takes the fact-file path like the main session's ([#4615](https://github.com/carrick-tools/carrick/issues/4615)) ([#4615](https://github.com/carrick-tools/carrick/issues/4615)) ([722f065](https://github.com/carrick-tools/carrick/commit/722f06523963659516f02b862db36dab30a16121))
* **hooks:** agent hooks find Carrick after a Node switch ([#4762](https://github.com/carrick-tools/carrick/issues/4762)) ([76581ff](https://github.com/carrick-tools/carrick/commit/76581ffd1b89c1389e18777968d3875464a3ac8a))
* **hook:** say fact lines again after a context compaction ([#5175](https://github.com/carrick-tools/carrick/issues/5175)) ([0800035](https://github.com/carrick-tools/carrick/commit/080003575392aa8d332d1b2d3970cb2d681862b3))
* **hook:** say the same-name line only when the similar answer judges the same job ([#5368](https://github.com/carrick-tools/carrick/issues/5368)) ([5fff084](https://github.com/carrick-tools/carrick/commit/5fff084e781bc37e04f5ebfdfbf24d72c3f058b8))
* **hook:** say when a folder's fact lines are off or partial ([#5184](https://github.com/carrick-tools/carrick/issues/5184)) ([ccb4f6c](https://github.com/carrick-tools/carrick/commit/ccb4f6c5e0dc643e1523e5ecc46368390bc6cd94))
* **hooks:** fact lines for a file in a subfolder on Windows ([#5219](https://github.com/carrick-tools/carrick/issues/5219)) ([6438d0b](https://github.com/carrick-tools/carrick/commit/6438d0bb0db2a66f18836391bfb99f6c46fe03f4))
* **hooks:** match Devin tool names so its edits, reads and commands get answers ([#5257](https://github.com/carrick-tools/carrick/issues/5257)) ([a1b878a](https://github.com/carrick-tools/carrick/commit/a1b878ab646aa8e13df56e1c4345105fe2f38635))
* **hooks:** print the similar-function block in a fact-file edit's own result ([#4633](https://github.com/carrick-tools/carrick/issues/4633)) ([1c6accd](https://github.com/carrick-tools/carrick/commit/1c6accde7d5d18ae70380b17e90d85112c86ddbf)), closes [#4632](https://github.com/carrick-tools/carrick/issues/4632)
* **hooks:** Stop says nothing when a change was not fully checked ([#5093](https://github.com/carrick-tools/carrick/issues/5093)) ([daba867](https://github.com/carrick-tools/carrick/commit/daba86714493b166495c7cd3f67bf60050d5529d))
* **hooks:** the clean line names the files edited, not operations "changed" ([#5106](https://github.com/carrick-tools/carrick/issues/5106)) ([9df56c1](https://github.com/carrick-tools/carrick/commit/9df56c130caab16a9297083fca6c7d3b1697face))
* **hook:** Stop counts a stated early break once and never contradicts it ([#4904](https://github.com/carrick-tools/carrick/issues/4904)) ([d072186](https://github.com/carrick-tools/carrick/commit/d072186a549b88de9e34c699c72b7850c7024d4d))
* **hook:** Stop says nothing about a re-check still running ([#4413](https://github.com/carrick-tools/carrick/issues/4413)) ([c074807](https://github.com/carrick-tools/carrick/commit/c074807dc8b62a5f90a84d65bff62575c0239492))
* **hook:** the Bash hook writes a post-bash timing row through timed ([#4415](https://github.com/carrick-tools/carrick/issues/4415)) ([#4435](https://github.com/carrick-tools/carrick/issues/4435)) ([3ddaa91](https://github.com/carrick-tools/carrick/commit/3ddaa917eef527fda96ff7dc33270f60ea09bb85))
* **init:** a change in the index's counts alone never rewrites the rules section ([#4999](https://github.com/carrick-tools/carrick/issues/4999)) ([344d211](https://github.com/carrick-tools/carrick/commit/344d211a5a45cd078b9021aa600aab1f19831e66))
* **init:** a second init re-reads the index when its project moved, and the fact file follows the project ([#5098](https://github.com/carrick-tools/carrick/issues/5098)) ([5e38bda](https://github.com/carrick-tools/carrick/commit/5e38bdaf89b503106ec5e566e9e0970978a8f1f8))
* **init:** help text no longer says four task skills (five ship) ([#5169](https://github.com/carrick-tools/carrick/issues/5169)) ([dd0e957](https://github.com/carrick-tools/carrick/commit/dd0e95778c0734bb46a6843fb8cf5618f35cf2b0))
* **init:** hooks in settings.local.json run from a subfolder or linked worktree ([#5245](https://github.com/carrick-tools/carrick/issues/5245)) ([cbbeebd](https://github.com/carrick-tools/carrick/commit/cbbeebd4a0d318214b18f4909787091da73aea7a)), closes [#5035](https://github.com/carrick-tools/carrick/issues/5035)
* **init:** init updates the Carrick files a team committed, so the commit it asks for exists ([#4979](https://github.com/carrick-tools/carrick/issues/4979)) ([5f72b63](https://github.com/carrick-tools/carrick/commit/5f72b63f19bbad39d47c6aa3c4d7ab8ceeb50346))
* **init:** refuse below the git root instead of setting up the folder as its own project ([#5261](https://github.com/carrick-tools/carrick/issues/5261)) ([0a18a54](https://github.com/carrick-tools/carrick/commit/0a18a54d0f4ed3429c4df6303ea4b667bf04bff3)), closes [#5035](https://github.com/carrick-tools/carrick/issues/5035)
* **init:** rule 5 tells the agent each edit is checked in the background ([#5079](https://github.com/carrick-tools/carrick/issues/5079)) ([9722dab](https://github.com/carrick-tools/carrick/commit/9722dab6e0233ecc0cb431f7665cd2d6681684a6)), closes [#5076](https://github.com/carrick-tools/carrick/issues/5076)
* **init:** say less at setup ([#5092](https://github.com/carrick-tools/carrick/issues/5092)) ([a5049dd](https://github.com/carrick-tools/carrick/commit/a5049ddc01957720b9c0c6c88c5739db149aa522))
* **init:** the exclude block keeps a running check's temporary files out of git status ([#4983](https://github.com/carrick-tools/carrick/issues/4983)) ([f85acde](https://github.com/carrick-tools/carrick/commit/f85acde9f3d0e7354cfa9b7aacb809fb8e44a9b5))
* **install:** a Deno repo with no lockfile still gets its dependencies ([#5097](https://github.com/carrick-tools/carrick/issues/5097)) ([c30de5d](https://github.com/carrick-tools/carrick/commit/c30de5dfac0d6ae26b3863a39236e9e4bae7ca39))
* **intents:** reuse a previous sentence only for the same function ([#5067](https://github.com/carrick-tools/carrick/issues/5067)) ([9ba3048](https://github.com/carrick-tools/carrick/commit/9ba30484ddb6fadeee0432cc328c498940e41611))
* **judge:** a field the served GraphQL schema declares and the record lacks reads unverifiable ([#4669](https://github.com/carrick-tools/carrick/issues/4669)) ([866a7e2](https://github.com/carrick-tools/carrick/commit/866a7e2e1d82c5ed5ff6bb9ec0da6bad4cd14e47))
* let Deno fetch modules from non-default hosts in install and type capture ([#5303](https://github.com/carrick-tools/carrick/issues/5303)) ([046b4d4](https://github.com/carrick-tools/carrick/commit/046b4d477c59e6f53a4c297d9ef5ec74c73de44b))
* **library:** save a decorated method no claim reads as no_op_claim ([#4821](https://github.com/carrick-tools/carrick/issues/4821)) ([c5cb722](https://github.com/carrick-tools/carrick/commit/c5cb722c3a137c80084133ffd3d48ccdda021dc3))
* **local-mode:** a re-check marks a verdict against a changed service in another repository ([#4837](https://github.com/carrick-tools/carrick/issues/4837)) ([731d4e5](https://github.com/carrick-tools/carrick/commit/731d4e5973ec258b5cbb58fbd53a6080f4add3a7)), closes [#4819](https://github.com/carrick-tools/carrick/issues/4819)
* **local-mode:** carrick refresh reads the hosted index only and the hook starts no scan ([#5326](https://github.com/carrick-tools/carrick/issues/5326)) ([a03d413](https://github.com/carrick-tools/carrick/commit/a03d413e195a2b5020750da6720bc802030d0afb))
* **local-mode:** the edit hook states only what the re-check's judge stated ([#4716](https://github.com/carrick-tools/carrick/issues/4716)) ([c13c271](https://github.com/carrick-tools/carrick/commit/c13c2713a7465ce9e1083be4ec0227d07ab30617))
* **local-mode:** the re-check lists each operation once ([#4714](https://github.com/carrick-tools/carrick/issues/4714)) ([5bbecb3](https://github.com/carrick-tools/carrick/commit/5bbecb397b378bb9e73c65799e3c275b13bb8233))
* **local-mode:** withhold line numbers about files that differ from the index ([#4842](https://github.com/carrick-tools/carrick/issues/4842)) ([f148401](https://github.com/carrick-tools/carrick/commit/f14840139378339fb34343998ea9962a9eaa9e27))
* **local:** a re-scan with no compiler engine says the check did not run ([#4875](https://github.com/carrick-tools/carrick/issues/4875)) ([9de530b](https://github.com/carrick-tools/carrick/commit/9de530ba1cee9f474b4fbfb93d324cb677a42678))
* **local:** a rescan at the held commit replaces the local copy ([#4853](https://github.com/carrick-tools/carrick/issues/4853)) ([37e49e2](https://github.com/carrick-tools/carrick/commit/37e49e2eddbb34aafabf49ee92b564278931cf80))
* **local:** each repo's hosted copy moves on its own ([#4838](https://github.com/carrick-tools/carrick/issues/4838)) ([f1d2e72](https://github.com/carrick-tools/carrick/commit/f1d2e72d1523e2ebd079abe50cde0969edb162f5))
* **local:** say it when a repo's local copy is kept back, in one sentence (T2) ([#4845](https://github.com/carrick-tools/carrick/issues/4845)) ([957ca7e](https://github.com/carrick-tools/carrick/commit/957ca7eae585dacd3ecef35e8a3c49090df77bd4))
* **lsp:** counterpart paths in the client's spelling; lens and definition span the line ([#5223](https://github.com/carrick-tools/carrick/issues/5223)) ([a9a1b82](https://github.com/carrick-tools/carrick/commit/a9a1b820d117b46663d56150b97579c48a86d221))
* **lsp:** the status bar names the workspace's services ([#911](https://github.com/carrick-tools/carrick/issues/911)) ([#5231](https://github.com/carrick-tools/carrick/issues/5231)) ([bbed4c9](https://github.com/carrick-tools/carrick/commit/bbed4c9b6e3525cb3ff035d273d8926ad424e695))
* **manifest:** a queue send with no stated scope types its payload at its request slot (T6b) ([#4625](https://github.com/carrick-tools/carrick/issues/4625)) ([f8becbc](https://github.com/carrick-tools/carrick/commit/f8becbca0a2ec76caf7a6be3f200121f265c3868))
* **manifest:** every socket emit site gets its own type entry and verdict ([#4780](https://github.com/carrick-tools/carrick/issues/4780)) ([1250d11](https://github.com/carrick-tools/carrick/commit/1250d11de3390a933967928637b4b8957999e535)), closes [#4779](https://github.com/carrick-tools/carrick/issues/4779)
* **match:** a same-name row is moved first only if it is in the score top six ([#4548](https://github.com/carrick-tools/carrick/issues/4548)) ([e54fcee](https://github.com/carrick-tools/carrick/commit/e54fcee9a022567b7573a13da20b93cfd1b5aa6a))
* **matched-pass:** own the deadline, stop the running service at the ceiling ([#5350](https://github.com/carrick-tools/carrick/issues/5350)) ([13a1556](https://github.com/carrick-tools/carrick/commit/13a15568c209bb513565623b1be8d98fc814556f))
* **match:** similar ranker breaks score ties by a total order ([#4411](https://github.com/carrick-tools/carrick/issues/4411)) ([cc48965](https://github.com/carrick-tools/carrick/commit/cc48965b676364fe0aa709c08a31bb5a57abfb2c))
* **npm:** a service with no rows asks for no engine admission and leaves no note ([#5008](https://github.com/carrick-tools/carrick/issues/5008)) ([#5009](https://github.com/carrick-tools/carrick/issues/5009)) ([1575896](https://github.com/carrick-tools/carrick/commit/1575896a5f403d760d3b2e4cd96d4fe91a96dbd6))
* **npm:** depend on @ts-morph/common with ts-morph's own range so yarn installs one copy ([#4719](https://github.com/carrick-tools/carrick/issues/4719)) ([#4722](https://github.com/carrick-tools/carrick/issues/4722)) ([30a952c](https://github.com/carrick-tools/carrick/commit/30a952c9527c7782e358216be8acd3cc4e3f0cf4))
* **npm:** editor rows name the dispatch case and drop the raw result code ([#5248](https://github.com/carrick-tools/carrick/issues/5248)) ([#5270](https://github.com/carrick-tools/carrick/issues/5270)) ([483444e](https://github.com/carrick-tools/carrick/commit/483444eef21d39edaac7a0a031d970ed1c1744cb))
* **npm:** go-to-definition gives no location when the counterpart line is unknown ([#5260](https://github.com/carrick-tools/carrick/issues/5260)) ([84dbded](https://github.com/carrick-tools/carrick/commit/84dbded31ff0c11be3ed99f1cc64304911076ea3))
* **npm:** never end a busy daemon of this build for a late hello ([#4991](https://github.com/carrick-tools/carrick/issues/4991)) ([#5006](https://github.com/carrick-tools/carrick/issues/5006)) ([a651f4e](https://github.com/carrick-tools/carrick/commit/a651f4eb2d0fcc9ba4b2ef4abb1e722773281b87))
* **npm:** the hook's root is the one .carrick folder a check reads (carrick[#1534](https://github.com/carrick-tools/carrick/issues/1534)) ([#4593](https://github.com/carrick-tools/carrick/issues/4593)) ([af07dd7](https://github.com/carrick-tools/carrick/commit/af07dd7db525da343a8d0991a0972c5fa0667935))
* **npm:** the platform package builder's addon is optional in its types ([#5452](https://github.com/carrick-tools/carrick/issues/5452)) ([5216081](https://github.com/carrick-tools/carrick/commit/5216081be744e512cb6af10a5ab20718c94abe7f))
* **pr-check:** a removal main's own commits placed is main's (F1 T3, [#5393](https://github.com/carrick-tools/carrick/issues/5393)) ([#5396](https://github.com/carrick-tools/carrick/issues/5396)) ([a9e2d26](https://github.com/carrick-tools/carrick/commit/a9e2d266dcbbc6c2ba6f566fb9ef271522851db6))
* **pr-check:** carry a service the PR leaves alone when only main changed it (F1-T2) ([#5407](https://github.com/carrick-tools/carrick/issues/5407)) ([a60d170](https://github.com/carrick-tools/carrick/commit/a60d17063857ff37fef4897c65ab06ce5781a222))
* **pr-check:** judge main's index per service when main moved since it (F1-T1) ([#5397](https://github.com/carrick-tools/carrick/issues/5397)) ([dfa77e7](https://github.com/carrick-tools/carrick/commit/dfa77e7f3e0f5d6bd7b2fb570ab8bfe6d8900cea))
* **pr-check:** replay main's setup when the PR leaves the manifests alone (E4) ([#5412](https://github.com/carrick-tools/carrick/issues/5412)) ([805a548](https://github.com/carrick-tools/carrick/commit/805a5488cccee632a018c31c421c26e9b5972737))
* **pr:** a removed HTTP route or procedure served by an unread registration the PR wrote is a candidate break row ([#3225](https://github.com/carrick-tools/carrick/issues/3225)) ([#4801](https://github.com/carrick-tools/carrick/issues/4801)) ([8bc98c9](https://github.com/carrick-tools/carrick/commit/8bc98c93f1a8c2b13773b0c1ad017b47a9a33fca))
* **pr:** a removed socket or pub/sub row served by an unread registration the PR wrote is a candidate ([#4756](https://github.com/carrick-tools/carrick/issues/4756)) ([aa8af6b](https://github.com/carrick-tools/carrick/commit/aa8af6bdb50e23a22e3b8505fcd16c78ed2eb827))
* **reach:** a changed schema file no longer makes the type reach whole ([#5404](https://github.com/carrick-tools/carrick/issues/5404)) ([d013c41](https://github.com/carrick-tools/carrick/commit/d013c4182150afa71b79e0d2933df641e1a5fc82))
* **read-place:** a listener or subscriber entry stores the position of its message parameter ([#4751](https://github.com/carrick-tools/carrick/issues/4751)) ([d228d14](https://github.com/carrick-tools/carrick/commit/d228d1418c28e9bb9eb6c750d11291b03a99148d)), closes [#4677](https://github.com/carrick-tools/carrick/issues/4677)
* **recheck:** a socket or pub/sub mismatch states the sender's type as sent and the listener's as expected ([#4772](https://github.com/carrick-tools/carrick/issues/4772)) ([5e92394](https://github.com/carrick-tools/carrick/commit/5e923942397b30c7e13fc1ba1eb53a26d50f1b95))
* **recheck:** keep the walks of carried services the re-check's scan also writes ([#4620](https://github.com/carrick-tools/carrick/issues/4620)) ([c5a9f0d](https://github.com/carrick-tools/carrick/commit/c5a9f0d61ec2622de01f6baa4862113d096086fb))
* **recheck:** verdict against a changed, un-reread service says so ([#4773](https://github.com/carrick-tools/carrick/issues/4773)) ([#4818](https://github.com/carrick-tools/carrick/issues/4818)) ([7e43b6d](https://github.com/carrick-tools/carrick/commit/7e43b6d68c7ace9b6c5b7024bf9a4540c151bf6b))
* removed.service names the removed side's service (carrick[#4292](https://github.com/carrick-tools/carrick/issues/4292) T1) ([#4339](https://github.com/carrick-tools/carrick/issues/4339)) ([0dfe832](https://github.com/carrick-tools/carrick/commit/0dfe8324e7edf5384fbd2786de06965866a58e8a))
* **repo:** untrack src/sidecar/node_modules and fail CI when one is tracked outside fixtures ([#5165](https://github.com/carrick-tools/carrick/issues/5165)) ([b587726](https://github.com/carrick-tools/carrick/commit/b587726b44289672a0ba684fa6edd91039fa87d3))
* **request_summary:** a function handed to a runner is named only by the call that handed it ([#5302](https://github.com/carrick-tools/carrick/issues/5302)) ([b37af43](https://github.com/carrick-tools/carrick/commit/b37af439ef4de6c1495c3388617a35bba85c8270))
* **request_summary:** a name slot over a lost walk says walk_lost ([#4452](https://github.com/carrick-tools/carrick/issues/4452)) ([#4488](https://github.com/carrick-tools/carrick/issues/4488)) ([53dc916](https://github.com/carrick-tools/carrick/commit/53dc916b1831632b46d85353768e133a05b3d9c4))
* **request_summary:** one answerer for a body function's value ([#4613](https://github.com/carrick-tools/carrick/issues/4613)) ([d33763a](https://github.com/carrick-tools/carrick/commit/d33763af3514a94e418b22a4586622757e2d2add))
* **request-summary:** a base-path row at a line its callers state goes (carrick[#4531](https://github.com/carrick-tools/carrick/issues/4531)) ([#4589](https://github.com/carrick-tools/carrick/issues/4589)) ([bf7d5bf](https://github.com/carrick-tools/carrick/commit/bf7d5bf867d31358d2913a89d12bc4c0f6328630))
* **request-summary:** a maker-bound name decided in a sibling file is read there ([#4471](https://github.com/carrick-tools/carrick/issues/4471)) ([07fb340](https://github.com/carrick-tools/carrick/commit/07fb34047e58661ca4625f4735cc141b9464199a))
* **request-summary:** a two-row caller states its own request (carrick[#4532](https://github.com/carrick-tools/carrick/issues/4532)) ([#4606](https://github.com/carrick-tools/carrick/issues/4606)) ([9fd01e1](https://github.com/carrick-tools/carrick/commit/9fd01e14a43523dcad2ddade1f30cf0accfb0ec0))
* **request-summary:** each spelling of a package asks its own maker (carrick[#4562](https://github.com/carrick-tools/carrick/issues/4562)) ([#4575](https://github.com/carrick-tools/carrick/issues/4575)) ([65a5fa7](https://github.com/carrick-tools/carrick/commit/65a5fa71b4b63a6a4f993c7c6bef9704ed140f26))
* **request-summary:** pooled maker values at two calls state the resolver's reason ([#4450](https://github.com/carrick-tools/carrick/issues/4450)) ([e4ffe0c](https://github.com/carrick-tools/carrick/commit/e4ffe0c022c635591a653fd07d9f354e1cff5982))
* **request-summary:** the declaration ask covers the siblings' members (carrick[#4445](https://github.com/carrick-tools/carrick/issues/4445) T1) ([#4481](https://github.com/carrick-tools/carrick/issues/4481)) ([3c7e45e](https://github.com/carrick-tools/carrick/commit/3c7e45e91c812ca177ab49cea0f149ac5aacfcc0))
* **scan:** a dependency-only manifest change keeps per-service reach beside a schema file or a scripts edit (E3, [#3115](https://github.com/carrick-tools/carrick/issues/3115)) ([#5411](https://github.com/carrick-tools/carrick/issues/5411)) ([9c9491f](https://github.com/carrick-tools/carrick/commit/9c9491fa0cca01edc471538d9397786c669f3c77))
* **scan:** name the file a slow discovery step is on, at info ([#3766](https://github.com/carrick-tools/carrick/issues/3766)) ([#4812](https://github.com/carrick-tools/carrick/issues/4812)) ([7cc23bc](https://github.com/carrick-tools/carrick/commit/7cc23bc8e361282d3585d8c1b0166c675c9491fc))
* **scanner:** a call through a computed key on a library receiver is saved with its key's reason ([#4327](https://github.com/carrick-tools/carrick/issues/4327) T0) ([#4363](https://github.com/carrick-tools/carrick/issues/4363)) ([0bdc84d](https://github.com/carrick-tools/carrick/commit/0bdc84d8365d69d51f96a7ceb9a5fe44d73f3c4d))
* **scanner:** a choice handed to a callee that builds the message name is no whole name ([#4365](https://github.com/carrick-tools/carrick/issues/4365)) ([#4368](https://github.com/carrick-tools/carrick/issues/4368)) ([fc4fcad](https://github.com/carrick-tools/carrick/commit/fc4fcad18bd99cf162b2b4115b1b27d1c98384e5))
* **scanner:** a guard in a loop body drops the element it skips ([#4265](https://github.com/carrick-tools/carrick/issues/4265)) ([#4322](https://github.com/carrick-tools/carrick/issues/4322)) ([6d7b836](https://github.com/carrick-tools/carrick/commit/6d7b836b09599f05a38374f131a9fd8b54719105))
* **scanner:** a lead whose name is unread says why ([#4500](https://github.com/carrick-tools/carrick/issues/4500)) ([#4550](https://github.com/carrick-tools/carrick/issues/4550)) ([250738c](https://github.com/carrick-tools/carrick/commit/250738c6277439b27e9492e4a38ae84e050c95d4))
* **scanner:** a loop variable over a stated list is one message name per element ([#4245](https://github.com/carrick-tools/carrick/issues/4245)) ([#4388](https://github.com/carrick-tools/carrick/issues/4388)) ([fd82d6b](https://github.com/carrick-tools/carrick/commit/fd82d6b50f90dc27179bc2dbba5def3bebba1f9c))
* **scanner:** a lost walk's sites say walk_lost ([#4437](https://github.com/carrick-tools/carrick/issues/4437)) ([bb73df9](https://github.com/carrick-tools/carrick/commit/bb73df9bb73151e64b16376868d314a3ec230114))
* **scanner:** a maker-bound queue name in a loop is read at the maker ([#4245](https://github.com/carrick-tools/carrick/issues/4245) T3) ([#4406](https://github.com/carrick-tools/carrick/issues/4406)) ([ce93149](https://github.com/carrick-tools/carrick/commit/ce9314981769445279a46f06f208d69e46fabf98))
* **scanner:** a maker-decided site reads its response at the labelled call ([#4319](https://github.com/carrick-tools/carrick/issues/4319) T1) ([#4384](https://github.com/carrick-tools/carrick/issues/4384)) ([237a051](https://github.com/carrick-tools/carrick/commit/237a0518ce42a03ac37ee0a7b49923bee7058502))
* **scanner:** a send a sibling makes on a maker's value is saved as missed_inside ([#4445](https://github.com/carrick-tools/carrick/issues/4445) T2) ([#4476](https://github.com/carrick-tools/carrick/issues/4476)) ([a5a9c9a](https://github.com/carrick-tools/carrick/commit/a5a9c9a223e2398f614c4cfe19222f4d925e5da2))
* **scanner:** a summary row of a labelled send states the label's method ([#4373](https://github.com/carrick-tools/carrick/issues/4373) T1) ([#4408](https://github.com/carrick-tools/carrick/issues/4408)) ([7c4b817](https://github.com/carrick-tools/carrick/commit/7c4b817546afdfb7ab03e588f8dc27de95d349c2))
* **scanner:** an unfollowable import that names only a package contests no exported object ([#4831](https://github.com/carrick-tools/carrick/issues/4831)) ([fbe5cf2](https://github.com/carrick-tools/carrick/commit/fbe5cf2bd46a46bd2a6619defa22b462bc273f2f))
* **scanner:** an unread procedure site makes its removed rows candidates ([#4554](https://github.com/carrick-tools/carrick/issues/4554)) ([0500517](https://github.com/carrick-tools/carrick/commit/0500517acae94f853b45db26bfbe5602a17fa53e))
* **scanner:** ask a hand-back caller only where its wrapper holds the transport ([#4270](https://github.com/carrick-tools/carrick/issues/4270)) ([#4301](https://github.com/carrick-tools/carrick/issues/4301)) ([d171470](https://github.com/carrick-tools/carrick/commit/d171470d7e465c9e0ac7541fdd40db53a2484f87))
* **scanner:** key an import's uses by its binding, not its name ([#4590](https://github.com/carrick-tools/carrick/issues/4590)) ([#4832](https://github.com/carrick-tools/carrick/issues/4832)) ([54c388d](https://github.com/carrick-tools/carrick/commit/54c388d97be20ca11c74869f4e566c5524a1a39e))
* **scanner:** the held-open fold step says why it keeps a request line ([#4374](https://github.com/carrick-tools/carrick/issues/4374)) ([#4533](https://github.com/carrick-tools/carrick/issues/4533)) ([bc39ccf](https://github.com/carrick-tools/carrick/commit/bc39ccf1a3a8485be7356022891f2e11fd4ff1bf))
* **scanner:** the model row at a maker site's labelled call goes ([#4319](https://github.com/carrick-tools/carrick/issues/4319) T2) ([#4505](https://github.com/carrick-tools/carrick/issues/4505)) ([71cd8b4](https://github.com/carrick-tools/carrick/commit/71cd8b4939ec2a69ebb810c50d6a05d582cfb8ec))
* **scope:** a changed schema file re-analyses only the services that read it ([#5424](https://github.com/carrick-tools/carrick/issues/5424)) ([af621dd](https://github.com/carrick-tools/carrick/commit/af621dd7a6a5c00d5588bed2d059adc0f9afac57))
* **scope:** name the refusing rule in the unread dependency move line ([#5471](https://github.com/carrick-tools/carrick/issues/5471)) ([5161ab9](https://github.com/carrick-tools/carrick/commit/5161ab970ed203a82bba939ac48421aaf271689c))
* **sidecar:** a consumer call result that is a bare type parameter or a generic library class states no type ([#4513](https://github.com/carrick-tools/carrick/issues/4513) P1) ([#4791](https://github.com/carrick-tools/carrick/issues/4791)) ([a5eae5e](https://github.com/carrick-tools/carrick/commit/a5eae5eaec741f6cf2282be142de6efca185508c))
* **sidecar:** a declared handler with no success reply body decides no_success_payload (T2a) ([#4795](https://github.com/carrick-tools/carrick/issues/4795)) ([74d38b4](https://github.com/carrick-tools/carrick/commit/74d38b4a6b24606f89b0715b6b49f53e22ce96f7))
* **sidecar:** a default-exported type is anchored by its declared name ([#4359](https://github.com/carrick-tools/carrick/issues/4359)) ([#4400](https://github.com/carrick-tools/carrick/issues/4400)) ([402ef9c](https://github.com/carrick-tools/carrick/commit/402ef9c51b1226c69e5ed920daaf7d219d7cbfba))
* **sidecar:** a GraphQL leaf is compared and stored in its scalar's sent type ([#4403](https://github.com/carrick-tools/carrick/issues/4403) T-B2) ([#4459](https://github.com/carrick-tools/carrick/issues/4459)) ([ac525a9](https://github.com/carrick-tools/carrick/commit/ac525a9824e5115bed0f5b94ec4b9c058d9a1777))
* **sidecar:** a located status-only call on the reply names no body ([#4300](https://github.com/carrick-tools/carrick/issues/4300)) ([#4337](https://github.com/carrick-tools/carrick/issues/4337)) ([94a4dd9](https://github.com/carrick-tools/carrick/commit/94a4dd962522bab660f838f51956f6d180605536))
* **sidecar:** a request read never takes an unrelated cast or a line's first expression ([#4709](https://github.com/carrick-tools/carrick/issues/4709)) ([#4711](https://github.com/carrick-tools/carrick/issues/4711)) ([51c4540](https://github.com/carrick-tools/carrick/commit/51c454066567e5d3ed1062918b97e9f6d7ef7efc))
* **sidecar:** a request read off the reply object answers reply_state ([#4700](https://github.com/carrick-tools/carrick/issues/4700)) ([746e390](https://github.com/carrick-tools/carrick/commit/746e3906c4d6f6e188bd937949a9319875926e70))
* **sidecar:** a returned send of a repository-declared reply reads the sent value ([#4283](https://github.com/carrick-tools/carrick/issues/4283)) ([#4299](https://github.com/carrick-tools/carrick/issues/4299)) ([63849c4](https://github.com/carrick-tools/carrick/commit/63849c46a152dc635f78ba528f7199eb9df95333))
* **sidecar:** a returned send that hands back the reply reads the sent value ([#4269](https://github.com/carrick-tools/carrick/issues/4269)) ([#4282](https://github.com/carrick-tools/carrick/issues/4282)) ([da828c1](https://github.com/carrick-tools/carrick/commit/da828c14874fdf2ebfc6d9e1e7d3134d03211b2b))
* **sidecar:** a root GraphQL scalar the server's serializer rejects is not read as compatible ([#4940](https://github.com/carrick-tools/carrick/issues/4940) B1) ([#4954](https://github.com/carrick-tools/carrick/issues/4954)) ([05bc32e](https://github.com/carrick-tools/carrick/commit/05bc32eeb692153f8a2bcd947abe580e0facb70a))
* **sidecar:** a service under a hoisted root install is not a bare checkout ([#4820](https://github.com/carrick-tools/carrick/issues/4820)) ([ff25b23](https://github.com/carrick-tools/carrick/commit/ff25b23429b5fb01191a6dcf4ad7f182867ea178))
* **sidecar:** a text or line anchor outside the row's own handler gives unknown (T2) ([#4727](https://github.com/carrick-tools/carrick/issues/4727)) ([6ebcd44](https://github.com/carrick-tools/carrick/commit/6ebcd448a9c0084d4e48d535cabc875a8444b6a8))
* **sidecar:** an open wrapper generic is not replaced by the next argument ([#4689](https://github.com/carrick-tools/carrick/issues/4689)) ([#4699](https://github.com/carrick-tools/carrick/issues/4699)) ([7354f2d](https://github.com/carrick-tools/carrick/commit/7354f2d5e97df67a0cdeab2b35d0bc6174945052))
* **sidecar:** an unread serialised-body handler keeps the sends it found ([#5139](https://github.com/carrick-tools/carrick/issues/5139)) ([8e36961](https://github.com/carrick-tools/carrick/commit/8e36961e0ed9d820e990fe1d60721d00c59b9348)), closes [#5133](https://github.com/carrick-tools/carrick/issues/5133)
* **sidecar:** call_result reads an open type parameter through through_call ([#4375](https://github.com/carrick-tools/carrick/issues/4375)) ([#4387](https://github.com/carrick-tools/carrick/issues/4387)) ([a757caf](https://github.com/carrick-tools/carrick/commit/a757caff3ad92616916c76836a9cb90253c9624b))
* **sidecar:** compare GraphQL fields the root record lacks or converts in the type the served schema declares ([#4732](https://github.com/carrick-tools/carrick/issues/4732)) ([229e25e](https://github.com/carrick-tools/carrick/commit/229e25e455d088e2aa8350223052edfacbc85bbb))
* **sidecar:** give each Deno project read its own graph root and replace shared cache files whole ([#5447](https://github.com/carrick-tools/carrick/issues/5447)) ([ff1129d](https://github.com/carrick-tools/carrick/commit/ff1129d6d1b79264bc164db1a98843ae48e433c3))
* **sidecar:** GraphQL producer responses are compared and stored in wire form ([#4275](https://github.com/carrick-tools/carrick/issues/4275) T1) ([#4399](https://github.com/carrick-tools/carrick/issues/4399)) ([e4410da](https://github.com/carrick-tools/carrick/commit/e4410da81fbbd6db5bee53d0d1030cb224530345))
* **sidecar:** held request rules apply below the top level; a zod 4 catch reads silent ([#5291](https://github.com/carrick-tools/carrick/issues/5291)) ([ba2068f](https://github.com/carrick-tools/carrick/commit/ba2068f0ad9b1fc44220597bf93f45aa0e6dbdb8)), closes [#5284](https://github.com/carrick-tools/carrick/issues/5284)
* **sidecar:** keep ambient-module imports and drop types names in the shadow ([#5431](https://github.com/carrick-tools/carrick/issues/5431)) ([#5435](https://github.com/carrick-tools/carrick/issues/5435)) ([459a2f8](https://github.com/carrick-tools/carrick/commit/459a2f8e691ea13d6675f73225dae15741340a3a))
* **sidecar:** npm test runs every top-level test file, same list as CI ([#4310](https://github.com/carrick-tools/carrick/issues/4310)) ([#4312](https://github.com/carrick-tools/carrick/issues/4312)) ([47f8eea](https://github.com/carrick-tools/carrick/commit/47f8eea0a215bfc0ac28268aa50de3d431f2cfe3))
* **sidecar:** one status-only shape; every registration on the ask's line ([#4341](https://github.com/carrick-tools/carrick/issues/4341), [#4309](https://github.com/carrick-tools/carrick/issues/4309)) ([#4383](https://github.com/carrick-tools/carrick/issues/4383)) ([5670672](https://github.com/carrick-tools/carrick/commit/5670672538750b4466de786b9f7d51c23bb33f78))
* **sidecar:** stop() kills a sidecar that ignores SIGTERM ([#4781](https://github.com/carrick-tools/carrick/issues/4781)) ([#4785](https://github.com/carrick-tools/carrick/issues/4785)) ([f5e4222](https://github.com/carrick-tools/carrick/commit/f5e422204002c707c8c68d73e808a467c965bd23))
* **sidecar:** the compiler engine's matched pass sets a service up as the scan does ([#5001](https://github.com/carrick-tools/carrick/issues/5001)) ([f71bf8e](https://github.com/carrick-tools/carrick/commit/f71bf8e6e681078bc9c375f2e15f90cdb91d9d04))
* **site_rows:** a fact replaces a same-key base-path row at its call ([#4434](https://github.com/carrick-tools/carrick/issues/4434)) ([#4465](https://github.com/carrick-tools/carrick/issues/4465)) ([84e4a13](https://github.com/carrick-tools/carrick/commit/84e4a137d5db6e1cfe429a0d5516a214e301e3f7))
* **site_rows:** a fact replaces the old-path rows of its own request ([#4436](https://github.com/carrick-tools/carrick/issues/4436)) ([b106961](https://github.com/carrick-tools/carrick/commit/b106961442b6e1083355242c2b5fdbe8cfbc1640))
* **site_rows:** a fact that restates an old-path row keeps its graph role (0.3.157 lost rows) ([#4509](https://github.com/carrick-tools/carrick/issues/4509)) ([36a32a7](https://github.com/carrick-tools/carrick/commit/36a32a791092f43da8cf32c972225ea4ee519e4a))
* **site_rows:** a row keyed as another site row at the same call is that row's ([#4470](https://github.com/carrick-tools/carrick/issues/4470)) ([a1e4ad2](https://github.com/carrick-tools/carrick/commit/a1e4ad2bf5c4df8f009046439f27f1b51fe2be13))
* **site-payloads:** a caller row takes the body slot of the site that yielded to it ([#4295](https://github.com/carrick-tools/carrick/issues/4295)) ([be332a6](https://github.com/carrick-tools/carrick/commit/be332a65bf2d894e93d18af08e625ceddc2ad839))
* **skills:** the audit skill classes similar functions by what they read, signature and a quoted difference ([#4896](https://github.com/carrick-tools/carrick/issues/4896)) ([caf0ba5](https://github.com/carrick-tools/carrick/commit/caf0ba5492b32669b74bf784e90e5029ad7c57b5))
* **skills:** the audit skill states its index, stops on an empty list and prices itself from a run ([#4887](https://github.com/carrick-tools/carrick/issues/4887)) ([8961910](https://github.com/carrick-tools/carrick/commit/8961910160054ed76aa57ab1a0941fc731c73755))
* **skills:** the audit's estimate is honest, every group is read once, and section D is one unit ([#5158](https://github.com/carrick-tools/carrick/issues/5158)) ([c58736f](https://github.com/carrick-tools/carrick/commit/c58736f24d20e16dd2dee4092506b56f55722284))
* Stop names a re-check that ran past its budget when an earlier Stop saw it running ([#5030](https://github.com/carrick-tools/carrick/issues/5030)) ([051d208](https://github.com/carrick-tools/carrick/commit/051d208224f2ec0a6594a5ddc82b1469ce3561ea))
* Stop names files that share a reason in one clause, not one sentence per file ([#5059](https://github.com/carrick-tools/carrick/issues/5059)) ([59b310a](https://github.com/carrick-tools/carrick/commit/59b310a6ea86c1a370784a21db6e1e149fbeda89))
* tell the answer from the map by a boundary on stdout ([#4357](https://github.com/carrick-tools/carrick/issues/4357)) ([#4369](https://github.com/carrick-tools/carrick/issues/4369)) ([cea2002](https://github.com/carrick-tools/carrick/commit/cea2002bb1c81576f6eea6e38e3d02c8acbd14e2))
* **trace:** a mount helper serves each caller's router under that caller's path ([#5320](https://github.com/carrick-tools/carrick/issues/5320)) ([a40fa2f](https://github.com/carrick-tools/carrick/commit/a40fa2fc613f58794cd66be0184fbae025588789))
* **trpc:** a removed procedure a client still calls states a break row ([#4559](https://github.com/carrick-tools/carrick/issues/4559)) ([a1027f8](https://github.com/carrick-tools/carrick/commit/a1027f8e4a98dce5452b5d55e0c1dfb423c409d1))
* **trpc:** judge a procedure pair from the consumer's own code ([#937](https://github.com/carrick-tools/carrick/issues/937) T-B) ([#4591](https://github.com/carrick-tools/carrick/issues/4591)) ([5016ae6](https://github.com/carrick-tools/carrick/commit/5016ae6e50c94a8a743ea5717da0628a39e6b1d6))
* **upload:** every presigned S3 PUT names its Content-Length, zero included ([#4809](https://github.com/carrick-tools/carrick/issues/4809)) ([6ea2fc2](https://github.com/carrick-tools/carrick/commit/6ea2fc2faebdd05ee59d3afa147f4eff85ef1a49))
* **url-normalizer:** an expression path segment keeps its true row ([#4514](https://github.com/carrick-tools/carrick/issues/4514) T1) ([#4523](https://github.com/carrick-tools/carrick/issues/4523)) ([96a4308](https://github.com/carrick-tools/carrick/commit/96a4308c7ca0a9cd7cccd9cdfcb6a941775a1a67))
* **url:** a declared variable read as import.meta.env.X strips from a template base ([#4844](https://github.com/carrick-tools/carrick/issues/4844)) ([9867ea7](https://github.com/carrick-tools/carrick/commit/9867ea702251f9537b306e3c288853146e3d4346))
* **usage:** count a busy day from a per-day tally the timings trim does not drop ([#5366](https://github.com/carrick-tools/carrick/issues/5366)) ([917f829](https://github.com/carrick-tools/carrick/commit/917f829d822ea9a28aa42b0729ae2c3fbb55555d))
* **visitor:** name a wrapped callback on an exported object for its member ([#4957](https://github.com/carrick-tools/carrick/issues/4957)) ([df177cb](https://github.com/carrick-tools/carrick/commit/df177cbe25a96038a91b7d52be24676cf550a266))


### Refactoring

* **check-probe:** the judge's message rules are exported for the early check (no behaviour change) ([#4760](https://github.com/carrick-tools/carrick/issues/4760)) ([5e74ae2](https://github.com/carrick-tools/carrick/commit/5e74ae27312a789fa5aaa79bf5a40bee5d2567d3))
* **check:** the similar-function ranker can be written and read back ([#4034](https://github.com/carrick-tools/carrick/issues/4034) T3-2) ([#4438](https://github.com/carrick-tools/carrick/issues/4438)) ([3f883ca](https://github.com/carrick-tools/carrick/commit/3f883ca363e9afed7a5889b4ea8cdbafa61e89a3))
* **scanner:** Default for InferredType, ApiEndpointDetails, ResolvedEndpoint ([#4320](https://github.com/carrick-tools/carrick/issues/4320)) ([#4321](https://github.com/carrick-tools/carrick/issues/4321)) ([a704c8f](https://github.com/carrick-tools/carrick/commit/a704c8f1c5a795000c4cd6ea025a4f918173981b))
* **sidecar:** one raw-TypeScript reader of a reply's HTTP status (T1) ([#4790](https://github.com/carrick-tools/carrick/issues/4790)) ([8f88238](https://github.com/carrick-tools/carrick/commit/8f88238b1979718c23262082ca7409faf115a637))


### Performance

* **compiler engine:** a tsrs signal hands back one question, not the whole infer request ([#5463](https://github.com/carrick-tools/carrick/issues/5463)) ([d4d5649](https://github.com/carrick-tools/carrick/commit/d4d5649bb4e65f917a19f7e43252d24a67be9be0))
* **compiler engine:** PR runs type only the aliases their change reaches ([#3105](https://github.com/carrick-tools/carrick/issues/3105)) ([#5413](https://github.com/carrick-tools/carrick/issues/5413)) ([61a59bd](https://github.com/carrick-tools/carrick/commit/61a59bdfdf0d4c5d9713d8eab83405f1d2ca556b))
* **compiler engine:** read the capture's files while types resolve ([#5423](https://github.com/carrick-tools/carrick/issues/5423)) ([2cfe4fe](https://github.com/carrick-tools/carrick/commit/2cfe4fe70a12667d9c9be6cebee00e507bb05e07))
* **compiler engine:** stop the implementations walk at the cap and search each node once per ask (carrick[#3374](https://github.com/carrick-tools/carrick/issues/3374)) ([#5457](https://github.com/carrick-tools/carrick/issues/5457)) ([cbd32cb](https://github.com/carrick-tools/carrick/commit/cbd32cb01e5415ee474019d77dc45577b0a3e051))
* **engine:** retype each consumer service at once, not one after another ([#5376](https://github.com/carrick-tools/carrick/issues/5376)) ([8a03d17](https://github.com/carrick-tools/carrick/commit/8a03d17d1f0deccaae7f4b6adcee3ac1d847913e))
* **held:** no twin pass after a request that changed no text ([#4567](https://github.com/carrick-tools/carrick/issues/4567)) ([604e236](https://github.com/carrick-tools/carrick/commit/604e2366ebf8f361924483201f872e44b2310367))
* **held:** the twin pass asks the compiler for all armed files at once ([#4568](https://github.com/carrick-tools/carrick/issues/4568)) ([1180f44](https://github.com/carrick-tools/carrick/commit/1180f44ee306111e51f32cb5c229a0c94e951038))
* **hook:** run the post-edit probe beside the fact lines ([#4594](https://github.com/carrick-tools/carrick/issues/4594)) ([1ca6194](https://github.com/carrick-tools/carrick/commit/1ca61948b3ab9a43bc0f0dac74eb5a140daa8e68))
* **local-mode:** one --each probe reads once ([#4389](https://github.com/carrick-tools/carrick/issues/4389)) ([#4507](https://github.com/carrick-tools/carrick/issues/4507)) ([3606814](https://github.com/carrick-tools/carrick/commit/3606814ceef21eeb3ceb3a013974d2f60ae5d643))
* **local-mode:** the probe reads a kept file, not every blob ([#4034](https://github.com/carrick-tools/carrick/issues/4034) T3-3) ([#4469](https://github.com/carrick-tools/carrick/issues/4469)) ([ecf8c8a](https://github.com/carrick-tools/carrick/commit/ecf8c8acc5451fa1e0edf47e5df3d26f15dc62a0))
* **local-mode:** the probe times each step and copies no blob ([#4426](https://github.com/carrick-tools/carrick/issues/4426)) ([aba4e35](https://github.com/carrick-tools/carrick/commit/aba4e35700ec6d57b4593fd10555068c2a79e19f)), closes [#4034](https://github.com/carrick-tools/carrick/issues/4034)
* **npm:** keep the snapshot's repos array in a small file (carrick[#5196](https://github.com/carrick-tools/carrick/issues/5196)) ([#5198](https://github.com/carrick-tools/carrick/issues/5198)) ([9edffef](https://github.com/carrick-tools/carrick/commit/9edffefad676df5a498554713057277300c5818d))
* **scan:** split and cut the file reader's answers wait ([#5419](https://github.com/carrick-tools/carrick/issues/5419)) ([d26c196](https://github.com/carrick-tools/carrick/commit/d26c1963b1092c33b2fee10840eb94aa7151a589))
* **sidecar:** capture self-check reads diagnostics for the stub's own files only ([#5386](https://github.com/carrick-tools/carrick/issues/5386)) ([#5387](https://github.com/carrick-tools/carrick/issues/5387)) ([49db20d](https://github.com/carrick-tools/carrick/commit/49db20deffe5ca1c2e01bdb597b6b9017019f007))
* **sidecar:** index the Deno resolver's package table once per project ([#5388](https://github.com/carrick-tools/carrick/issues/5388)) ([#5390](https://github.com/carrick-tools/carrick/issues/5390)) ([16a334c](https://github.com/carrick-tools/carrick/commit/16a334c46ee09e02510fb288be235ba8b68bb31a))
* **sidecar:** keep the Deno resolver's answers across program rebuilds ([#5389](https://github.com/carrick-tools/carrick/issues/5389)) ([#5391](https://github.com/carrick-tools/carrick/issues/5391)) ([ec8739d](https://github.com/carrick-tools/carrick/commit/ec8739d978e59aa278fafd4af74b9260e95b7170))
* **sidecar:** name implementations without TypeScript's display mapping (R2-3) ([#5403](https://github.com/carrick-tools/carrick/issues/5403)) ([d2b2131](https://github.com/carrick-tools/carrick/commit/d2b2131f7a2d56f204b34c1b1be48ffa54242d49))


### Documentation

* add carrick-audit to the task skills reference ([#5147](https://github.com/carrick-tools/carrick/issues/5147)) ([1a290e1](https://github.com/carrick-tools/carrick/commit/1a290e1dc046e145715c09aaaed56b0429356f2a))
* **check:** --no-rescan wording matches the probe that never walks ([#4405](https://github.com/carrick-tools/carrick/issues/4405)) ([7f4c844](https://github.com/carrick-tools/carrick/commit/7f4c8445d88618de0c6c9ab2fc95e39431db2312))
* **check:** .carrick/probe/, the kept reads --no-rescan answers from ([#4034](https://github.com/carrick-tools/carrick/issues/4034) T3-docs) ([#4506](https://github.com/carrick-tools/carrick/issues/4506)) ([26e522c](https://github.com/carrick-tools/carrick/commit/26e522c16d25e8de4011624b86630186c8f4454b))
* **init:** what init hides from git, what it leaves to the team, and how new skills arrive ([#4905](https://github.com/carrick-tools/carrick/issues/4905)) ([ef54ee4](https://github.com/carrick-tools/carrick/commit/ef54ee44b34aa101fb1bf8b47daeb2003d302c3a))
* **local-mode:** a changed operation name lists the calls it strands ([#5375](https://github.com/carrick-tools/carrick/issues/5375)) ([92c6af9](https://github.com/carrick-tools/carrick/commit/92c6af9c95343b229d87759c9c735ae9068a2bbb))
* **local-mode:** a shared file's re-check reads its readers ([#4412](https://github.com/carrick-tools/carrick/issues/4412)) ([#4475](https://github.com/carrick-tools/carrick/issues/4475)) ([4bd8145](https://github.com/carrick-tools/carrick/commit/4bd8145168357600b8e850e071cd038cc16920ee))
* **readme:** GitHub App first, five skills, get_findings, no Action workflow ([#5188](https://github.com/carrick-tools/carrick/issues/5188)) ([83e4ce3](https://github.com/carrick-tools/carrick/commit/83e4ce3bf4f8ff90d919910090e5e8a46a15877c))
* **readme:** the census row and the pull request line match the product ([#5189](https://github.com/carrick-tools/carrick/issues/5189)) ([#5239](https://github.com/carrick-tools/carrick/issues/5239)) ([026668b](https://github.com/carrick-tools/carrick/commit/026668b7aee16da48ca2213170dd3911762baef9))
* **task-skills:** carrick-drift reads its pairs from get_project_map ([#5131](https://github.com/carrick-tools/carrick/issues/5131)) ([251d725](https://github.com/carrick-tools/carrick/commit/251d7250e4cf58c8bc0d89a92e82d33476cc9cdf))
* **task-skills:** carrick-reuse is the targeted check only ([#5135](https://github.com/carrick-tools/carrick/issues/5135)) ([7d28038](https://github.com/carrick-tools/carrick/commit/7d280381c65c9a888725cf2ec9ce1ac42b64725c))
* **task-skills:** which agent's files init writes, the temp-file exclude line, and a team's committed files ([#4992](https://github.com/carrick-tools/carrick/issues/4992)) ([7367114](https://github.com/carrick-tools/carrick/commit/73671141a5b751030ba2de168b4e6765ff27a35d))
* the audit covers the whole project and waits for a go-ahead ([#5150](https://github.com/carrick-tools/carrick/issues/5150)) ([35fae19](https://github.com/carrick-tools/carrick/commit/35fae19e3670db9db0998d2d87b3c31c12b5c57a))
* the Carrick section in AGENTS.md is one line, and the rules are in .carrick/RULES.md ([#5066](https://github.com/carrick-tools/carrick/issues/5066)) ([b90c155](https://github.com/carrick-tools/carrick/commit/b90c155c7dc60aff02f54ee9540bf65e9024f7bc))
* the census row of the skills reference matches the skill ([#5255](https://github.com/carrick-tools/carrick/issues/5255)) ([6d9c3b6](https://github.com/carrick-tools/carrick/commit/6d9c3b65fac23e073df1bc07742099bef36ca8d1))
* the edit hook lists the functions a new function may already exist as ([#4386](https://github.com/carrick-tools/carrick/issues/4386)) ([6bb76cc](https://github.com/carrick-tools/carrick/commit/6bb76cc05ae9e0fb3325f7792403bdd0be5cbca6))
* **update-check:** hook entries call the launcher, not a bare carrick ([#4763](https://github.com/carrick-tools/carrick/issues/4763)) ([c821e03](https://github.com/carrick-tools/carrick/commit/c821e0351c439280409576aa2ddf6fa97aac4118))


### CI/CD

* **plugin:** install the packed package on Node 26, the newest current line ([#4761](https://github.com/carrick-tools/carrick/issues/4761)) ([2e736e8](https://github.com/carrick-tools/carrick/commit/2e736e8d5dccd82767b549739989b4e9a4d02fc5))
* rebalance Rust test shards and install nextest from a pinned binary ([#4566](https://github.com/carrick-tools/carrick/issues/4566)) ([2c6230d](https://github.com/carrick-tools/carrick/commit/2c6230dc0d87c4d66d972f3e60de0e1f9a0bacc1))
* resolve "latest" to the newest release that carries the Linux asset ([#4454](https://github.com/carrick-tools/carrick/issues/4454)) ([563e9bd](https://github.com/carrick-tools/carrick/commit/563e9bd7c0084f3c597bed90e228b69d0bd93e97)), closes [#4451](https://github.com/carrick-tools/carrick/issues/4451)
* shed the slowest Rust test shards onto the lightest ([#4580](https://github.com/carrick-tools/carrick/issues/4580)) ([0e447de](https://github.com/carrick-tools/carrick/commit/0e447dec489aac1375f4d70c3c41f4123d9b2474))
* **sidecar:** the shard runner kills and names a hung test file ([#4752](https://github.com/carrick-tools/carrick/issues/4752)) ([#4757](https://github.com/carrick-tools/carrick/issues/4757)) ([da23e6a](https://github.com/carrick-tools/carrick/commit/da23e6a580cdf583f3500193630f70cd4b63c9c6))

## [0.3.204](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.203...carrick-v0.3.204) (2026-12-12)


### Bug Fixes

* **engine:** rewrite module paths before the 320-character cut in row type text ([#5467](https://github.com/carrick-tools/carrick/issues/5467)) ([#5468](https://github.com/carrick-tools/carrick/issues/5468)) ([90506c9](https://github.com/carrick-tools/carrick/commit/90506c9336d3a3cf510ca4c1ffbaea2e47105f23))
* **scope:** name the refusing rule in the unread dependency move line ([#5471](https://github.com/carrick-tools/carrick/issues/5471)) ([5161ab9](https://github.com/carrick-tools/carrick/commit/5161ab970ed203a82bba939ac48421aaf271689c))

## [0.3.203](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.202...carrick-v0.3.203) (2026-12-11)


### Features

* **engine:** a push run says what reusing stored answers would take (log only) ([#5464](https://github.com/carrick-tools/carrick/issues/5464)) ([28e190a](https://github.com/carrick-tools/carrick/commit/28e190a98fb62008fdc74995f861f10212233d9f))


### Bug Fixes

* **local-mode:** carrick refresh reads the hosted index only and the hook starts no scan ([#5326](https://github.com/carrick-tools/carrick/issues/5326)) ([a03d413](https://github.com/carrick-tools/carrick/commit/a03d413e195a2b5020750da6720bc802030d0afb))


### Performance

* **compiler engine:** a tsrs signal hands back one question, not the whole infer request ([#5463](https://github.com/carrick-tools/carrick/issues/5463)) ([d4d5649](https://github.com/carrick-tools/carrick/commit/d4d5649bb4e65f917a19f7e43252d24a67be9be0))

## [0.3.202](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.201...carrick-v0.3.202) (2026-12-11)


### Features

* **compiler engine:** count the tsrs bridge's calls and re-anchorings, keep a fall-back's response ([#5440](https://github.com/carrick-tools/carrick/issues/5440)) ([73591d9](https://github.com/carrick-tools/carrick/commit/73591d93d37cc94abdd1b698bd4e1f7950df272f))
* **compiler engine:** go-to-definition on tsrs without the language service (T6) ([#5445](https://github.com/carrick-tools/carrick/issues/5445)) ([ec28999](https://github.com/carrick-tools/carrick/commit/ec289993c5126b9d89a04723c80bff91982ee2fa))
* **compiler engine:** split the prescreen log line into add time, answer time, reached and carried calls ([#5458](https://github.com/carrick-tools/carrick/issues/5458)) ([0be9505](https://github.com/carrick-tools/carrick/commit/0be9505541b3abdb86179799f115f887e84c66bc))
* **compiler engine:** the unwidened pass on the tsrs bridge builds no TypeScript 6 program (tsrs T5) ([#5444](https://github.com/carrick-tools/carrick/issues/5444)) ([4f28fc7](https://github.com/carrick-tools/carrick/commit/4f28fc718110f51797f613252e2ac316fa1444a9))
* **sidecar:** position_rows program_files (walk P4 part 1) ([#5449](https://github.com/carrick-tools/carrick/issues/5449)) ([d886802](https://github.com/carrick-tools/carrick/commit/d886802a5ff8146e2ab16c2231fd44e208dbe73e))


### Bug Fixes

* **compiler engine:** a held tsrs engine frees its recipes and facade objects and restarts at its build cap ([#5443](https://github.com/carrick-tools/carrick/issues/5443)) ([fa2905d](https://github.com/carrick-tools/carrick/commit/fa2905d2475510a22924e62fc4f2f31966de4be7))
* **compiler engine:** tsrs lists inherited members and reads DOM text as TypeScript 6 does ([#5436](https://github.com/carrick-tools/carrick/issues/5436)) ([#5450](https://github.com/carrick-tools/carrick/issues/5450)) ([dbff7ea](https://github.com/carrick-tools/carrick/commit/dbff7ea73fc4dc3cfe096b67047326eb94629329))
* **npm:** the platform package builder's addon is optional in its types ([#5452](https://github.com/carrick-tools/carrick/issues/5452)) ([5216081](https://github.com/carrick-tools/carrick/commit/5216081be744e512cb6af10a5ab20718c94abe7f))


### Performance

* **compiler engine:** stop the implementations walk at the cap and search each node once per ask (carrick[#3374](https://github.com/carrick-tools/carrick/issues/3374)) ([#5457](https://github.com/carrick-tools/carrick/issues/5457)) ([cbd32cb](https://github.com/carrick-tools/carrick/commit/cbd32cb01e5415ee474019d77dc45577b0a3e051))

## [0.3.201](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.200...carrick-v0.3.201) (2026-12-10)


### Features

* **pr-check:** a PR run takes main's saved implementations answers for calls its change cannot move ([#5417](https://github.com/carrick-tools/carrick/issues/5417)) ([f6b3948](https://github.com/carrick-tools/carrick/commit/f6b3948cb1f48b1b45e2b8d5db83f218ff991cba))
* **pr-check:** a PR run takes main's saved library verdicts and asks no definitions for carried aliases ([#5426](https://github.com/carrick-tools/carrick/issues/5426)) ([e808fc5](https://github.com/carrick-tools/carrick/commit/e808fc521498fa5a22f9c8e7afc891ea64f9ed94))
* **scan:** fill a carried service from its stored walk rows (K-S2, stacked on [#5382](https://github.com/carrick-tools/carrick/issues/5382)) ([#5427](https://github.com/carrick-tools/carrick/issues/5427)) ([1b045a0](https://github.com/carrick-tools/carrick/commit/1b045a03b83994bc7607677e12bf420e7c573554))
* **sidecar:** compiler engine takes a diff's changed files on a built program ([#5420](https://github.com/carrick-tools/carrick/issues/5420)) ([842771d](https://github.com/carrick-tools/carrick/commit/842771dac58f28981398adbce2d7a6aeaa21f4f5))


### Bug Fixes

* **compiler engine:** a warmed capture's process answers the definitions that read its stub ([#5422](https://github.com/carrick-tools/carrick/issues/5422)) ([#5432](https://github.com/carrick-tools/carrick/issues/5432)) ([7d00e8b](https://github.com/carrick-tools/carrick/commit/7d00e8b839f4c2ea059fa6234e1f5d0871aa3642))
* **scope:** a changed schema file re-analyses only the services that read it ([#5424](https://github.com/carrick-tools/carrick/issues/5424)) ([af621dd](https://github.com/carrick-tools/carrick/commit/af621dd7a6a5c00d5588bed2d059adc0f9afac57))
* **sidecar:** keep ambient-module imports and drop types names in the shadow ([#5431](https://github.com/carrick-tools/carrick/issues/5431)) ([#5435](https://github.com/carrick-tools/carrick/issues/5435)) ([459a2f8](https://github.com/carrick-tools/carrick/commit/459a2f8e691ea13d6675f73225dae15741340a3a))


### Performance

* **compiler engine:** read the capture's files while types resolve ([#5423](https://github.com/carrick-tools/carrick/issues/5423)) ([2cfe4fe](https://github.com/carrick-tools/carrick/commit/2cfe4fe70a12667d9c9be6cebee00e507bb05e07))
* **scan:** split and cut the file reader's answers wait ([#5419](https://github.com/carrick-tools/carrick/issues/5419)) ([d26c196](https://github.com/carrick-tools/carrick/commit/d26c1963b1092c33b2fee10840eb94aa7151a589))

## [0.3.200](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.199...carrick-v0.3.200) (2026-12-10)


### Bug Fixes

* **pr-check:** carry a service the PR leaves alone when only main changed it (F1-T2) ([#5407](https://github.com/carrick-tools/carrick/issues/5407)) ([a60d170](https://github.com/carrick-tools/carrick/commit/a60d17063857ff37fef4897c65ab06ce5781a222))
* **pr-check:** replay main's setup when the PR leaves the manifests alone (E4) ([#5412](https://github.com/carrick-tools/carrick/issues/5412)) ([805a548](https://github.com/carrick-tools/carrick/commit/805a5488cccee632a018c31c421c26e9b5972737))
* **scan:** a dependency-only manifest change keeps per-service reach beside a schema file or a scripts edit (E3, [#3115](https://github.com/carrick-tools/carrick/issues/3115)) ([#5411](https://github.com/carrick-tools/carrick/issues/5411)) ([9c9491f](https://github.com/carrick-tools/carrick/commit/9c9491fa0cca01edc471538d9397786c669f3c77))


### Performance

* **compiler engine:** PR runs type only the aliases their change reaches ([#3105](https://github.com/carrick-tools/carrick/issues/3105)) ([#5413](https://github.com/carrick-tools/carrick/issues/5413)) ([61a59bd](https://github.com/carrick-tools/carrick/commit/61a59bdfdf0d4c5d9713d8eab83405f1d2ca556b))

## [0.3.199](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.198...carrick-v0.3.199) (2026-12-10)


### Features

* **reach:** a changed JSON module reaches its importers instead of going whole ([#5377](https://github.com/carrick-tools/carrick/issues/5377)) ([1d6ded4](https://github.com/carrick-tools/carrick/commit/1d6ded4a2992ee8184027d047e81541f9b15db62))
* **reach:** write the per-service reach line at info, with where a repo input moved ([#5400](https://github.com/carrick-tools/carrick/issues/5400)) ([e470d7d](https://github.com/carrick-tools/carrick/commit/e470d7d0a4eb01716b77b9d0e52a9b602c46539f))


### Bug Fixes

* **pr-check:** a removal main's own commits placed is main's (F1 T3, [#5393](https://github.com/carrick-tools/carrick/issues/5393)) ([#5396](https://github.com/carrick-tools/carrick/issues/5396)) ([a9e2d26](https://github.com/carrick-tools/carrick/commit/a9e2d266dcbbc6c2ba6f566fb9ef271522851db6))
* **pr-check:** judge main's index per service when main moved since it (F1-T1) ([#5397](https://github.com/carrick-tools/carrick/issues/5397)) ([dfa77e7](https://github.com/carrick-tools/carrick/commit/dfa77e7f3e0f5d6bd7b2fb570ab8bfe6d8900cea))
* **reach:** a changed schema file no longer makes the type reach whole ([#5404](https://github.com/carrick-tools/carrick/issues/5404)) ([d013c41](https://github.com/carrick-tools/carrick/commit/d013c4182150afa71b79e0d2933df641e1a5fc82))


### Performance

* **engine:** retype each consumer service at once, not one after another ([#5376](https://github.com/carrick-tools/carrick/issues/5376)) ([8a03d17](https://github.com/carrick-tools/carrick/commit/8a03d17d1f0deccaae7f4b6adcee3ac1d847913e))
* **sidecar:** capture self-check reads diagnostics for the stub's own files only ([#5386](https://github.com/carrick-tools/carrick/issues/5386)) ([#5387](https://github.com/carrick-tools/carrick/issues/5387)) ([49db20d](https://github.com/carrick-tools/carrick/commit/49db20deffe5ca1c2e01bdb597b6b9017019f007))
* **sidecar:** index the Deno resolver's package table once per project ([#5388](https://github.com/carrick-tools/carrick/issues/5388)) ([#5390](https://github.com/carrick-tools/carrick/issues/5390)) ([16a334c](https://github.com/carrick-tools/carrick/commit/16a334c46ee09e02510fb288be235ba8b68bb31a))
* **sidecar:** keep the Deno resolver's answers across program rebuilds ([#5389](https://github.com/carrick-tools/carrick/issues/5389)) ([#5391](https://github.com/carrick-tools/carrick/issues/5391)) ([ec8739d](https://github.com/carrick-tools/carrick/commit/ec8739d978e59aa278fafd4af74b9260e95b7170))
* **sidecar:** name implementations without TypeScript's display mapping (R2-3) ([#5403](https://github.com/carrick-tools/carrick/issues/5403)) ([d2b2131](https://github.com/carrick-tools/carrick/commit/d2b2131f7a2d56f204b34c1b1be48ffa54242d49))

## [0.3.198](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.197...carrick-v0.3.198) (2026-12-09)


### Features

* **compiler-engine:** log program build time and file count at info (A1 F-time) ([#5365](https://github.com/carrick-tools/carrick/issues/5365)) ([b3faf78](https://github.com/carrick-tools/carrick/commit/b3faf78abe524eae40e23833ead91953cc777748))
* **scanner:** say where a re-read service's time goes ([#5371](https://github.com/carrick-tools/carrick/issues/5371)) ([3eff706](https://github.com/carrick-tools/carrick/commit/3eff706ddbb0044ec77be6fd8f68c0ef3a880352))


### Bug Fixes

* **call-graph:** a call through an unproven value is a possible caller ([#5372](https://github.com/carrick-tools/carrick/issues/5372)) ([96f2f63](https://github.com/carrick-tools/carrick/commit/96f2f639620884ed42bb84ebde516a08981e3c0c))
* **check:** name the calls an edit strands when a served operation changes name ([#5374](https://github.com/carrick-tools/carrick/issues/5374)) ([66e16db](https://github.com/carrick-tools/carrick/commit/66e16db1ee964419405fd8989a3057a57a6dee0b))
* **engine:** time the whole program build in the program built in line ([#5378](https://github.com/carrick-tools/carrick/issues/5378)) ([585f7c5](https://github.com/carrick-tools/carrick/commit/585f7c583000fce018996e23de3ed46d7c209147))
* **hook:** say the same-name line only when the similar answer judges the same job ([#5368](https://github.com/carrick-tools/carrick/issues/5368)) ([5fff084](https://github.com/carrick-tools/carrick/commit/5fff084e781bc37e04f5ebfdfbf24d72c3f058b8))
* **usage:** count a busy day from a per-day tally the timings trim does not drop ([#5366](https://github.com/carrick-tools/carrick/issues/5366)) ([917f829](https://github.com/carrick-tools/carrick/commit/917f829d822ea9a28aa42b0729ae2c3fbb55555d))


### Documentation

* **local-mode:** a changed operation name lists the calls it strands ([#5375](https://github.com/carrick-tools/carrick/issues/5375)) ([92c6af9](https://github.com/carrick-tools/carrick/commit/92c6af9c95343b229d87759c9c735ae9068a2bbb))

## [0.3.197](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.196...carrick-v0.3.197) (2026-12-09)


### Features

* **matched-pass:** keep a type the change cannot reach ([#5358](https://github.com/carrick-tools/carrick/issues/5358)) ([daba813](https://github.com/carrick-tools/carrick/commit/daba81303a800830ec586fea54c2d6871e801abe))
* **scanner:** decide which files a change reaches once per re-read service, on push runs too ([#5353](https://github.com/carrick-tools/carrick/issues/5353)) ([4eb7fbb](https://github.com/carrick-tools/carrick/commit/4eb7fbb794516d5c5a832e0add5a47cc1960869f))
* **sidecar:** log capture stages and the type stage's split at info level ([#5351](https://github.com/carrick-tools/carrick/issues/5351)) ([46e9781](https://github.com/carrick-tools/carrick/commit/46e9781edfffa091536fff213acd03405941a7b1))


### Bug Fixes

* **change-scope:** a missing alias target names only the paths its mapping probed ([#5346](https://github.com/carrick-tools/carrick/issues/5346)) ([d74231b](https://github.com/carrick-tools/carrick/commit/d74231b4e167f974f537680f931dc9a1688b7a07))
* **matched-pass:** own the deadline, stop the running service at the ceiling ([#5350](https://github.com/carrick-tools/carrick/issues/5350)) ([13a1556](https://github.com/carrick-tools/carrick/commit/13a15568c209bb513565623b1be8d98fc814556f))

## [0.3.196](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.195...carrick-v0.3.196) (2026-12-02)


### Bug Fixes

* **change_scope:** an uploading run writes every carried service at HEAD ([#5338](https://github.com/carrick-tools/carrick/issues/5338)) ([5b2c745](https://github.com/carrick-tools/carrick/commit/5b2c7452a49cd4c6842b4b47ba5c4f36f8f28399))

## [0.3.195](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.194...carrick-v0.3.195) (2026-12-02)


### Bug Fixes

* **change_scope:** a carried service takes HEAD's manifest projection ([#5335](https://github.com/carrick-tools/carrick/issues/5335)) ([ece0a91](https://github.com/carrick-tools/carrick/commit/ece0a91286ff55fb3d25067e0545c220f125fdfa))

## [0.3.194](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.193...carrick-v0.3.194) (2026-12-02)


### Bug Fixes

* **graphql:** serve a committed printed schema the server's code defines ([#5307](https://github.com/carrick-tools/carrick/issues/5307)) ([#5316](https://github.com/carrick-tools/carrick/issues/5316)) ([a8bee78](https://github.com/carrick-tools/carrick/commit/a8bee786b077e6d63a4c026a94b8a3fc1dcae4e2))

## [0.3.193](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.192...carrick-v0.3.193) (2026-12-02)


### Features

* **editor:** break on save marks the line that caused the break ([#5254](https://github.com/carrick-tools/carrick/issues/5254)) ([2e60bee](https://github.com/carrick-tools/carrick/commit/2e60beea02521a8bc5701d718e9e11ba07f5ec4a))
* **editor:** carrick.findSimilar, an on-demand find similar functions command ([#5274](https://github.com/carrick-tools/carrick/issues/5274)) ([f19171b](https://github.com/carrick-tools/carrick/commit/f19171b51c3e4aca4a4da241f1c01eab3354f287))
* **editor:** the status bar says what the last check covered ([#5256](https://github.com/carrick-tools/carrick/issues/5256)) ([773cad1](https://github.com/carrick-tools/carrick/commit/773cad199b08d57cba19482a6c586a2504d338a4))
* **facts:** say when an edit leaves a stored route or call site unwritten ([#5238](https://github.com/carrick-tools/carrick/issues/5238)) ([d6002b7](https://github.com/carrick-tools/carrick/commit/d6002b74b45452816b556f67c780ca215dd9037f))
* **held:** check a route whose reply already differs from its caller's type, leaving out the properties that differ ([#5277](https://github.com/carrick-tools/carrick/issues/5277)) ([d5b9558](https://github.com/carrick-tools/carrick/commit/d5b95587d6521c6f75604f468d616f30713b4646))
* **held:** check what a route accepts, from its callers' sent types ([#5287](https://github.com/carrick-tools/carrick/issues/5287)) ([06ad66f](https://github.com/carrick-tools/carrick/commit/06ad66f9dc73dfe4150580150bc0cdb636125655))
* **hook:** name the line that caused a break when it is in another file ([#5283](https://github.com/carrick-tools/carrick/issues/5283)) ([fa82c16](https://github.com/carrick-tools/carrick/commit/fa82c160e45983ae8b8dbab184feb04c4fefa60f))
* **init:** connect Devin Desktop and Antigravity to the MCP server ([#5258](https://github.com/carrick-tools/carrick/issues/5258)) ([a246c26](https://github.com/carrick-tools/carrick/commit/a246c263a7417221dfd75c564486a06f8bad4332))
* **lsp:** callers lens for functions and types used from other services ([#5226](https://github.com/carrick-tools/carrick/issues/5226)) ([1b635b0](https://github.com/carrick-tools/carrick/commit/1b635b040d45e7b2a39fc1cca3233216e266032f))
* **lsp:** the editor shows the compiler engine's break on save ([#878](https://github.com/carrick-tools/carrick/issues/878)) ([#5232](https://github.com/carrick-tools/carrick/issues/5232)) ([b107d69](https://github.com/carrick-tools/carrick/commit/b107d69ee77004416a1687fe3e408b65db505b4f))
* **request_summary:** a callback an in-repo runner runs is named at the run or the handing call ([#5317](https://github.com/carrick-tools/carrick/issues/5317)) ([b74c794](https://github.com/carrick-tools/carrick/commit/b74c794e05f40d5e5dee2e29d2c7323ec0d464ae))
* **sidecar:** publish the request rules as declarations beside the message rules ([#5286](https://github.com/carrick-tools/carrick/issues/5286)) ([6d0e13b](https://github.com/carrick-tools/carrick/commit/6d0e13bcc0d1f18ff70f40db770ba6ab2bc46595)), closes [#5284](https://github.com/carrick-tools/carrick/issues/5284)


### Bug Fixes

* **editor:** last-check list marks broken routes, reason on its own line, repeats counted ([#5296](https://github.com/carrick-tools/carrick/issues/5296)) ([56caca8](https://github.com/carrick-tools/carrick/commit/56caca828a5cee0f0ed811113fde676bb7701125))
* **editor:** no index row outside the workspace; picker placeholder is the lens title ([#5244](https://github.com/carrick-tools/carrick/issues/5244)) ([2f5bb2d](https://github.com/carrick-tools/carrick/commit/2f5bb2df9a8b64102d9545a5659dae9cfac5216c))
* **editor:** one diagnostics channel per client; relative paths in the callers picker ([#5269](https://github.com/carrick-tools/carrick/issues/5269)) ([82e09b5](https://github.com/carrick-tools/carrick/commit/82e09b548871a0c0b9c46b37faea1bd420ad425e))
* **held:** a break row follows its route when lines are added or removed above it ([#5304](https://github.com/carrick-tools/carrick/issues/5304)) ([1660bbb](https://github.com/carrick-tools/carrick/commit/1660bbb3bc6ad80db7e0800edbd6f56710fc113a))
* **held:** a check keeps its place and verdict when an edit rewrites the value a route sends ([#5267](https://github.com/carrick-tools/carrick/issues/5267)) ([ee90ea5](https://github.com/carrick-tools/carrick/commit/ee90ea5710f1eff9221e89370091604f81a46085))
* **held:** index commit not fetched is said plainly and re-tried without a restart ([#5276](https://github.com/carrick-tools/carrick/issues/5276)) ([ad563df](https://github.com/carrick-tools/carrick/commit/ad563df07889add9340fdb61628228f3fe458d6d))
* **held:** look up the cause of a break for every edit ask ([#5282](https://github.com/carrick-tools/carrick/issues/5282)) ([ca23912](https://github.com/carrick-tools/carrick/commit/ca23912ce2fceb37b40b900d0882c2db0c73180b))
* **held:** the first gate of a main-checkout engine started by an edit reads the index commit's text ([#5052](https://github.com/carrick-tools/carrick/issues/5052)) ([#5233](https://github.com/carrick-tools/carrick/issues/5233)) ([5a54921](https://github.com/carrick-tools/carrick/commit/5a549219b4ffd4a3df7805de4948c4b740d363c1))
* **hooks:** match Devin tool names so its edits, reads and commands get answers ([#5257](https://github.com/carrick-tools/carrick/issues/5257)) ([a1b878a](https://github.com/carrick-tools/carrick/commit/a1b878ab646aa8e13df56e1c4345105fe2f38635))
* **init:** hooks in settings.local.json run from a subfolder or linked worktree ([#5245](https://github.com/carrick-tools/carrick/issues/5245)) ([cbbeebd](https://github.com/carrick-tools/carrick/commit/cbbeebd4a0d318214b18f4909787091da73aea7a)), closes [#5035](https://github.com/carrick-tools/carrick/issues/5035)
* **init:** refuse below the git root instead of setting up the folder as its own project ([#5261](https://github.com/carrick-tools/carrick/issues/5261)) ([0a18a54](https://github.com/carrick-tools/carrick/commit/0a18a54d0f4ed3429c4df6303ea4b667bf04bff3)), closes [#5035](https://github.com/carrick-tools/carrick/issues/5035)
* let Deno fetch modules from non-default hosts in install and type capture ([#5303](https://github.com/carrick-tools/carrick/issues/5303)) ([046b4d4](https://github.com/carrick-tools/carrick/commit/046b4d477c59e6f53a4c297d9ef5ec74c73de44b))
* **lsp:** the status bar names the workspace's services ([#911](https://github.com/carrick-tools/carrick/issues/911)) ([#5231](https://github.com/carrick-tools/carrick/issues/5231)) ([bbed4c9](https://github.com/carrick-tools/carrick/commit/bbed4c9b6e3525cb3ff035d273d8926ad424e695))
* **npm:** editor rows name the dispatch case and drop the raw result code ([#5248](https://github.com/carrick-tools/carrick/issues/5248)) ([#5270](https://github.com/carrick-tools/carrick/issues/5270)) ([483444e](https://github.com/carrick-tools/carrick/commit/483444eef21d39edaac7a0a031d970ed1c1744cb))
* **npm:** go-to-definition gives no location when the counterpart line is unknown ([#5260](https://github.com/carrick-tools/carrick/issues/5260)) ([84dbded](https://github.com/carrick-tools/carrick/commit/84dbded31ff0c11be3ed99f1cc64304911076ea3))
* **request_summary:** a function handed to a runner is named only by the call that handed it ([#5302](https://github.com/carrick-tools/carrick/issues/5302)) ([b37af43](https://github.com/carrick-tools/carrick/commit/b37af439ef4de6c1495c3388617a35bba85c8270))
* **sidecar:** held request rules apply below the top level; a zod 4 catch reads silent ([#5291](https://github.com/carrick-tools/carrick/issues/5291)) ([ba2068f](https://github.com/carrick-tools/carrick/commit/ba2068f0ad9b1fc44220597bf93f45aa0e6dbdb8)), closes [#5284](https://github.com/carrick-tools/carrick/issues/5284)
* **trace:** a mount helper serves each caller's router under that caller's path ([#5320](https://github.com/carrick-tools/carrick/issues/5320)) ([a40fa2f](https://github.com/carrick-tools/carrick/commit/a40fa2fc613f58794cd66be0184fbae025588789))


### Documentation

* **readme:** the census row and the pull request line match the product ([#5189](https://github.com/carrick-tools/carrick/issues/5189)) ([#5239](https://github.com/carrick-tools/carrick/issues/5239)) ([026668b](https://github.com/carrick-tools/carrick/commit/026668b7aee16da48ca2213170dd3911762baef9))
* the census row of the skills reference matches the skill ([#5255](https://github.com/carrick-tools/carrick/issues/5255)) ([6d9c3b6](https://github.com/carrick-tools/carrick/commit/6d9c3b65fac23e073df1bc07742099bef36ca8d1))

## [0.3.192](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.191...carrick-v0.3.192) (2026-11-30)


### Bug Fixes

* **hooks:** fact lines for a file in a subfolder on Windows ([#5219](https://github.com/carrick-tools/carrick/issues/5219)) ([6438d0b](https://github.com/carrick-tools/carrick/commit/6438d0bb0db2a66f18836391bfb99f6c46fe03f4))

## [0.3.191](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.190...carrick-v0.3.191) (2026-11-29)


### Features

* **facts:** say what a route in another repo accepts when its client file is read ([#5210](https://github.com/carrick-tools/carrick/issues/5210)) ([568730d](https://github.com/carrick-tools/carrick/commit/568730d0ff58a0e65f9152e17a31162a6897a9fd))
* **facts:** the request line follows its own response line, and new code that calls the sender reaches it ([#5212](https://github.com/carrick-tools/carrick/issues/5212)) ([ae70b82](https://github.com/carrick-tools/carrick/commit/ae70b821742e388231fcebabe808979319d31ed8))

## [0.3.190](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.189...carrick-v0.3.190) (2026-11-29)


### Features

* **facts:** name a changed file's caller at its moved line ([#5195](https://github.com/carrick-tools/carrick/issues/5195)) ([2e0d903](https://github.com/carrick-tools/carrick/commit/2e0d90301733d612288fe7432af31f553db3c7aa))
* **facts:** name the caller files when no caller can be proven ([#5199](https://github.com/carrick-tools/carrick/issues/5199)) ([f2a8089](https://github.com/carrick-tools/carrick/commit/f2a80890e89f11775ea0928149fb7362f8da224e))


### Performance

* **npm:** keep the snapshot's repos array in a small file (carrick[#5196](https://github.com/carrick-tools/carrick/issues/5196)) ([#5198](https://github.com/carrick-tools/carrick/issues/5198)) ([9edffef](https://github.com/carrick-tools/carrick/commit/9edffefad676df5a498554713057277300c5818d))


### Documentation

* **readme:** GitHub App first, five skills, get_findings, no Action workflow ([#5188](https://github.com/carrick-tools/carrick/issues/5188)) ([83e4ce3](https://github.com/carrick-tools/carrick/commit/83e4ce3bf4f8ff90d919910090e5e8a46a15877c))

## [0.3.189](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.188...carrick-v0.3.189) (2026-11-28)


### Features

* **facts:** a fn or op line names the callers proven on disk and counts the rest ([#5185](https://github.com/carrick-tools/carrick/issues/5185)) ([25222d1](https://github.com/carrick-tools/carrick/commit/25222d150aad97afd20bfd83e7f53dae3c929a8b))
* **scanner:** skip minified files before the scan reads them ([#5178](https://github.com/carrick-tools/carrick/issues/5178)) ([c840050](https://github.com/carrick-tools/carrick/commit/c840050994af865e5841cb19c76a0b8a61ba80b2))


### Bug Fixes

* **facts:** a folder with repos in two projects keeps the fact lines of its main project ([#5182](https://github.com/carrick-tools/carrick/issues/5182)) ([1157db8](https://github.com/carrick-tools/carrick/commit/1157db8ebd8b981967d6e9fd9d981c31a76cd7a1))
* **facts:** an edit that changes only comment or blank lines touches nothing ([#5177](https://github.com/carrick-tools/carrick/issues/5177)) ([689c176](https://github.com/carrick-tools/carrick/commit/689c176c80b8bec71690db7a6f1e619648c5ed1a)), closes [#5173](https://github.com/carrick-tools/carrick/issues/5173)
* **hook:** one hook result never exceeds what the harness passes whole ([#5183](https://github.com/carrick-tools/carrick/issues/5183)) ([199fdee](https://github.com/carrick-tools/carrick/commit/199fdee02879b7cef87bc0cc628c5665cc352f3b))
* **hook:** say fact lines again after a context compaction ([#5175](https://github.com/carrick-tools/carrick/issues/5175)) ([0800035](https://github.com/carrick-tools/carrick/commit/080003575392aa8d332d1b2d3970cb2d681862b3))
* **hook:** say when a folder's fact lines are off or partial ([#5184](https://github.com/carrick-tools/carrick/issues/5184)) ([ccb4f6c](https://github.com/carrick-tools/carrick/commit/ccb4f6c5e0dc643e1523e5ecc46368390bc6cd94))
* **init:** help text no longer says four task skills (five ship) ([#5169](https://github.com/carrick-tools/carrick/issues/5169)) ([dd0e957](https://github.com/carrick-tools/carrick/commit/dd0e95778c0734bb46a6843fb8cf5618f35cf2b0))
* **repo:** untrack src/sidecar/node_modules and fail CI when one is tracked outside fixtures ([#5165](https://github.com/carrick-tools/carrick/issues/5165)) ([b587726](https://github.com/carrick-tools/carrick/commit/b587726b44289672a0ba684fa6edd91039fa87d3))

## [0.3.188](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.187...carrick-v0.3.188) (2026-11-25)


### Bug Fixes

* **skills:** the audit's estimate is honest, every group is read once, and section D is one unit ([#5158](https://github.com/carrick-tools/carrick/issues/5158)) ([c58736f](https://github.com/carrick-tools/carrick/commit/c58736f24d20e16dd2dee4092506b56f55722284))

## [0.3.187](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.186...carrick-v0.3.187) (2026-11-25)


### Documentation

* add carrick-audit to the task skills reference ([#5147](https://github.com/carrick-tools/carrick/issues/5147)) ([1a290e1](https://github.com/carrick-tools/carrick/commit/1a290e1dc046e145715c09aaaed56b0429356f2a))
* the audit covers the whole project and waits for a go-ahead ([#5150](https://github.com/carrick-tools/carrick/issues/5150)) ([35fae19](https://github.com/carrick-tools/carrick/commit/35fae19e3670db9db0998d2d87b3c31c12b5c57a))

## [0.3.186](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.185...carrick-v0.3.186) (2026-11-24)


### Features

* **doctor:** tell why the compiler check holds nothing ([#5133](https://github.com/carrick-tools/carrick/issues/5133) T1) ([#5138](https://github.com/carrick-tools/carrick/issues/5138)) ([705d525](https://github.com/carrick-tools/carrick/commit/705d52531f8a7ca060f3dcd642c666e95fcc0696))


### Bug Fixes

* **sidecar:** an unread serialised-body handler keeps the sends it found ([#5139](https://github.com/carrick-tools/carrick/issues/5139)) ([8e36961](https://github.com/carrick-tools/carrick/commit/8e36961e0ed9d820e990fe1d60721d00c59b9348)), closes [#5133](https://github.com/carrick-tools/carrick/issues/5133)

## [0.3.185](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.184...carrick-v0.3.185) (2026-11-24)


### Features

* **held:** cap live worktree slots, add an off switch (T3) ([#5117](https://github.com/carrick-tools/carrick/issues/5117)) ([d5192fa](https://github.com/carrick-tools/carrick/commit/d5192fa9082d47284cfd77ed993854dabdc5aad7))
* **held:** clone main's shadow for a worktree ([#5114](https://github.com/carrick-tools/carrick/issues/5114)) ([21ebeef](https://github.com/carrick-tools/carrick/commit/21ebeefd02680a84cf41c0df76e31be916c9df31))
* **held:** serve a worktree edit from a clone of main's shadow ([#5038](https://github.com/carrick-tools/carrick/issues/5038) T2) ([#5115](https://github.com/carrick-tools/carrick/issues/5115)) ([0a854d9](https://github.com/carrick-tools/carrick/commit/0a854d9bccb1bf297d048505c3b1e9baf8ba2ade))
* **hook:** tell an agent in a linked worktree where the rules file is ([#5134](https://github.com/carrick-tools/carrick/issues/5134)) ([#5136](https://github.com/carrick-tools/carrick/issues/5136)) ([24deb4d](https://github.com/carrick-tools/carrick/commit/24deb4d20d1d5413ffd90d74d96329df9ea4b8ab))
* **skills:** drift proves in source whether a difference can break; census looks up every endpoint's callers ([#5130](https://github.com/carrick-tools/carrick/issues/5130)) ([23a31c5](https://github.com/carrick-tools/carrick/commit/23a31c580959b04620d3fe418a0bf48f453fac6d))
* **skills:** make carrick-audit a full audit that states its cost first ([#5127](https://github.com/carrick-tools/carrick/issues/5127)) ([c72d3b9](https://github.com/carrick-tools/carrick/commit/c72d3b95e88c8cf6f05c4bef9c3d9cc50e51498c))
* **skills:** the whole-project duplicate ask loads carrick-audit; reuse keeps the targeted check ([#5132](https://github.com/carrick-tools/carrick/issues/5132)) ([7f1f801](https://github.com/carrick-tools/carrick/commit/7f1f801d1da1e247a7af014cf35f52730f3d517e))


### Bug Fixes

* **held:** a worktree edit made while its slot waits for main is still checked ([#5137](https://github.com/carrick-tools/carrick/issues/5137)) ([a55f664](https://github.com/carrick-tools/carrick/commit/a55f66425b71ac71c42002adf8264a2f84b8dc69))
* **held:** no held ask is lost while the daemon is busy ([#5119](https://github.com/carrick-tools/carrick/issues/5119)) ([267ba69](https://github.com/carrick-tools/carrick/commit/267ba6982b4087dba0ac3a643125be7a4039ae94))
* **held:** the daemon and detached hook children never keep the hook's directory ([#5123](https://github.com/carrick-tools/carrick/issues/5123)) ([991c120](https://github.com/carrick-tools/carrick/commit/991c1206e05365fe3c7474a3fb3dacda9e9d2f8c))
* **held:** worktree dependency guard ignores main's untracked build output ([#5038](https://github.com/carrick-tools/carrick/issues/5038)) ([#5122](https://github.com/carrick-tools/carrick/issues/5122)) ([4ef3695](https://github.com/carrick-tools/carrick/commit/4ef3695753318b84ee0a19f22c0a2b9e0c23a61f))
* **hook:** a counterpart edited in the session's own worktree holds the stale-copy break ([#5124](https://github.com/carrick-tools/carrick/issues/5124)) ([b0a0518](https://github.com/carrick-tools/carrick/commit/b0a05181d9d2f0c0b20537dda029e872ddeb52ed))
* **hook:** no service re-read or whole-change check from a linked worktree ([#5038](https://github.com/carrick-tools/carrick/issues/5038) T4) ([#5118](https://github.com/carrick-tools/carrick/issues/5118)) ([0c3339c](https://github.com/carrick-tools/carrick/commit/0c3339c01ccd354e170c16c1a77a2363da9112f8))
* **hook:** reuse block speaks only for a function the edit added ([#5125](https://github.com/carrick-tools/carrick/issues/5125)) ([323f06f](https://github.com/carrick-tools/carrick/commit/323f06f6964738806ede315e066fc821080b9c80))


### Documentation

* **task-skills:** carrick-drift reads its pairs from get_project_map ([#5131](https://github.com/carrick-tools/carrick/issues/5131)) ([251d725](https://github.com/carrick-tools/carrick/commit/251d7250e4cf58c8bc0d89a92e82d33476cc9cdf))
* **task-skills:** carrick-reuse is the targeted check only ([#5135](https://github.com/carrick-tools/carrick/issues/5135)) ([7d28038](https://github.com/carrick-tools/carrick/commit/7d280381c65c9a888725cf2ec9ce1ac42b64725c))

## [0.3.184](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.183...carrick-v0.3.184) (2026-11-24)


### Bug Fixes

* **hooks:** a change to both sides of a contract is judged by the whole-change check, not against a stale copy ([#5107](https://github.com/carrick-tools/carrick/issues/5107)) ([3e4b522](https://github.com/carrick-tools/carrick/commit/3e4b5225b3b4dc467747509860fe54cffe812684))
* **hooks:** the clean line names the files edited, not operations "changed" ([#5106](https://github.com/carrick-tools/carrick/issues/5106)) ([9df56c1](https://github.com/carrick-tools/carrick/commit/9df56c130caab16a9297083fca6c7d3b1697face))

## [0.3.183](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.182...carrick-v0.3.183) (2026-11-23)


### Bug Fixes

* **install:** a Deno repo with no lockfile still gets its dependencies ([#5097](https://github.com/carrick-tools/carrick/issues/5097)) ([c30de5d](https://github.com/carrick-tools/carrick/commit/c30de5dfac0d6ae26b3863a39236e9e4bae7ca39))

## [0.3.182](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.181...carrick-v0.3.182) (2026-11-23)


### Bug Fixes

* **held:** an edit above and below a reply no longer moves its check onto another node ([#5099](https://github.com/carrick-tools/carrick/issues/5099)) ([b1a7071](https://github.com/carrick-tools/carrick/commit/b1a70719704ad959dff66298b1fdf7d5a9120666))
* **init:** a second init re-reads the index when its project moved, and the fact file follows the project ([#5098](https://github.com/carrick-tools/carrick/issues/5098)) ([5e38bda](https://github.com/carrick-tools/carrick/commit/5e38bdaf89b503106ec5e566e9e0970978a8f1f8))

## [0.3.181](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.180...carrick-v0.3.181) (2026-11-23)


### Bug Fixes

* **cli:** a finished index run no longer points at a command the CLI does not offer ([#5095](https://github.com/carrick-tools/carrick/issues/5095)) ([168f010](https://github.com/carrick-tools/carrick/commit/168f0107aebd4c385931ee036771197de0e847bb))
* **hooks:** Stop says nothing when a change was not fully checked ([#5093](https://github.com/carrick-tools/carrick/issues/5093)) ([daba867](https://github.com/carrick-tools/carrick/commit/daba86714493b166495c7cd3f67bf60050d5529d))
* **init:** say less at setup ([#5092](https://github.com/carrick-tools/carrick/issues/5092)) ([a5049dd](https://github.com/carrick-tools/carrick/commit/a5049ddc01957720b9c0c6c88c5739db149aa522))

## [0.3.180](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.179...carrick-v0.3.180) (2026-11-23)


### Features

* += of literal text on a URL local reads per way (S8 T3) ([#4214](https://github.com/carrick-tools/carrick/issues/4214)) ([5c51df6](https://github.com/carrick-tools/carrick/commit/5c51df6a494f07acd117e5830fc3ab12db263afd))
* **boundary:** save an unparsed declaration text on the service boundary ([#4226](https://github.com/carrick-tools/carrick/issues/4226)) ([#4650](https://github.com/carrick-tools/carrick/issues/4650)) ([d6a4653](https://github.com/carrick-tools/carrick/commit/d6a46532bff8f90f3ed41bf2411c292e078ad6dd))
* **check:** PR run lists what each added function may already exist as (cloud[#3490](https://github.com/carrick-tools/carrick/issues/3490) T3a) ([#4409](https://github.com/carrick-tools/carrick/issues/4409)) ([ed34d46](https://github.com/carrick-tools/carrick/commit/ed34d46d3c5a0446474b8c4e942d4f8fb42541cb))
* **check:** print possible pairs a model found for the changed files ([#4982](https://github.com/carrick-tools/carrick/issues/4982)) ([48181fb](https://github.com/carrick-tools/carrick/commit/48181fb7e04c5ffbab1caea0f83e191595b348b6))
* **compiler engine:** a handler slot may take a function or a file path (or_file) ([#3962](https://github.com/carrick-tools/carrick/issues/3962)) ([ea24f61](https://github.com/carrick-tools/carrick/commit/ea24f6179550dfaed6584b02df4f1c12c8958bf0))
* **compiler engine:** a schema-validated request names its schema's declaration ([#2148](https://github.com/carrick-tools/carrick/issues/2148) H3) ([#4417](https://github.com/carrick-tools/carrick/issues/4417)) ([2b3d12a](https://github.com/carrick-tools/carrick/commit/2b3d12ae3b7f840d40c9279fbabf4b5f2411fced))
* **compiler engine:** a type that reads another service's declaration is unverifiable ([#1047](https://github.com/carrick-tools/carrick/issues/1047) J1-1) ([#3889](https://github.com/carrick-tools/carrick/issues/3889)) ([efe2256](https://github.com/carrick-tools/carrick/commit/efe22564a13c375408af01619fb911e308d533ae))
* **compiler engine:** every answer names the declared home of the type it printed ([#2148](https://github.com/carrick-tools/carrick/issues/2148) H1) ([#4338](https://github.com/carrick-tools/carrick/issues/4338)) ([8cd419e](https://github.com/carrick-tools/carrick/commit/8cd419ea8a5f4017af5df83ba4f1eef21e4c8106))
* **compiler engine:** judge a procedure call by the consumer's own code in the retype ([#937](https://github.com/carrick-tools/carrick/issues/937) T-A) ([#4578](https://github.com/carrick-tools/carrick/issues/4578)) ([f49ba0c](https://github.com/carrick-tools/carrick/commit/f49ba0cc04a473d78326ad699aa2a570880e0695))
* **compiler-engine:** verifier accepts protocol graphql on a server make (S2a) ([#4054](https://github.com/carrick-tools/carrick/issues/4054)) ([5aec76b](https://github.com/carrick-tools/carrick/commit/5aec76bfa15a4ef89b509f037552df257d746615))
* **compiler-engine:** verify invoke_client claims ([#3439](https://github.com/carrick-tools/carrick/issues/3439) S) ([#3970](https://github.com/carrick-tools/carrick/issues/3970)) ([b6efc47](https://github.com/carrick-tools/carrick/commit/b6efc4700c5f36badab59f411dfff125547c6d33))
* **compiler-engine:** verify path-less mounts, handle mounts and pass-through scopes (K1a) ([#3930](https://github.com/carrick-tools/carrick/issues/3930)) ([78773c9](https://github.com/carrick-tools/carrick/commit/78773c9d564f570fa1d8babfd29f5f962a98c481))
* **compiler-engine:** write_shadow action for a held-open compiler ([#4491](https://github.com/carrick-tools/carrick/issues/4491)) ([bc12519](https://github.com/carrick-tools/carrick/commit/bc125191a516322efe3cc1db29c07da697fb3cb6))
* **config:** a declared operation row names the carrick.json line that declares it ([#4002](https://github.com/carrick-tools/carrick/issues/4002)) ([665d397](https://github.com/carrick-tools/carrick/commit/665d397d2d98acad003ae2a5616d10dec24c6890))
* **discovery:** a named function a library runner is handed is walked ([#3442](https://github.com/carrick-tools/carrick/issues/3442)) ([#3901](https://github.com/carrick-tools/carrick/issues/3901)) ([fdff807](https://github.com/carrick-tools/carrick/commit/fdff807fe7cb055cdac8226fb2bc3d6863f3d985))
* **engine:** export the judge's GraphQL rules for the held check (S-G1) ([#4679](https://github.com/carrick-tools/carrick/issues/4679)) ([6e00de1](https://github.com/carrick-tools/carrick/commit/6e00de19bd6072afa592f2f7fca709562bf4c0f8))
* **engine:** one wire rule and the judge's tolerances for the held check; site finder action (S1) ([#4527](https://github.com/carrick-tools/carrick/issues/4527)) ([116e0e3](https://github.com/carrick-tools/carrick/commit/116e0e31c78588ff53066d2a37b17ff95d7a2f0f))
* **engine:** one writer stores the place of every value ask (carrick[#4244](https://github.com/carrick-tools/carrick/issues/4244) T1) ([#4254](https://github.com/carrick-tools/carrick/issues/4254)) ([52048a9](https://github.com/carrick-tools/carrick/commit/52048a9b680b8e1eea6e42043864641d0e770a6e))
* **fact layer:** the text reader reads this.&lt;field&gt; set from a constructor parameter ([#3678](https://github.com/carrick-tools/carrick/issues/3678) S6-2) ([#4024](https://github.com/carrick-tools/carrick/issues/4024)) ([231300e](https://github.com/carrick-tools/carrick/commit/231300ea398e75a0fbfcec3966526461055143e4))
* **facts:** contract line and chain line on by default; off with "0" ([#4664](https://github.com/carrick-tools/carrick/issues/4664)) ([24d1508](https://github.com/carrick-tools/carrick/commit/24d1508f41e5080b92727b430ee45c194e1ba6ba))
* **facts:** print the contract line on an edit behind CARRICK_CONTRACT_LINES ([#4225](https://github.com/carrick-tools/carrick/issues/4225)) ([91a09e2](https://github.com/carrick-tools/carrick/commit/91a09e2aa19584b66b7ff8e77ec5b43009bb5ea2))
* **facts:** store contract rows behind an opt-in switch ([#4223](https://github.com/carrick-tools/carrick/issues/4223)) ([d8d5ad8](https://github.com/carrick-tools/carrick/commit/d8d5ad85aaec04e30ec554b08ec22265a79efb6a))
* **facts:** the laptop hook prints request-direction contract lines (A6-L) ([#4646](https://github.com/carrick-tools/carrick/issues/4646)) ([09ffad0](https://github.com/carrick-tools/carrick/commit/09ffad0d0dd04f565834c4cf850e757717052567))
* **held:** an early break's sentence is true for the edited side ([#4767](https://github.com/carrick-tools/carrick/issues/4767)) ([a5c9d40](https://github.com/carrick-tools/carrick/commit/a5c9d4040359e527d36eab5a9b636523744201cf))
* **held:** fact store and check overlay for GraphQL send-form rows (L-G1a) ([#4681](https://github.com/carrick-tools/carrick/issues/4681)) ([3eed7dd](https://github.com/carrick-tools/carrick/commit/3eed7dd67d7949d6d578a069cc4950d6746d92cf))
* **held:** one LSP framer and the Engine interface (part 3 T3) ([#4492](https://github.com/carrick-tools/carrick/issues/4492)) ([af9fa95](https://github.com/carrick-tools/carrick/commit/af9fa95f1c4b42b30f44032a8e52791e2b40996c))
* **held:** place checks at the producer's send positions and read them in the runtime (part 3 L1 + L2) ([#4528](https://github.com/carrick-tools/carrick/issues/4528)) ([ad399c2](https://github.com/carrick-tools/carrick/commit/ad399c2eed31b02ef88bb1ca91f2b354229422eb))
* **held:** place, arm and attribute route checks (part 3 T4) ([#4489](https://github.com/carrick-tools/carrick/issues/4489)) ([df86d80](https://github.com/carrick-tools/carrick/commit/df86d80be0e6bb20867153e9d51578cd08e8318a))
* **held:** show what the compiler check does not check ([#4897](https://github.com/carrick-tools/carrick/issues/4897)) ([ccc346f](https://github.com/carrick-tools/carrick/commit/ccc346f88bb6a21af2e34a04f834750f45ae2243))
* **held:** the compiler check is on by default ([#4910](https://github.com/carrick-tools/carrick/issues/4910)) ([49fde03](https://github.com/carrick-tools/carrick/commit/49fde0343c1a602da53371ed831363b9003f3b5b))
* **held:** the daemon knows its build; a daemon of another build is replaced ([#4629](https://github.com/carrick-tools/carrick/issues/4629)) ([9109967](https://github.com/carrick-tools/carrick/commit/9109967cc95800f126c13a3f645edcc7c46aaaee))
* **held:** the daemon's request log names where each answer's time went ([#4563](https://github.com/carrick-tools/carrick/issues/4563)) ([2f69eac](https://github.com/carrick-tools/carrick/commit/2f69eac8aa2a7d3018be1aa47b90d3cca117adf8))
* **held:** the early answer states a socket emit break and the re-check confirms it ([#4777](https://github.com/carrick-tools/carrick/issues/4777)) ([24d9e0d](https://github.com/carrick-tools/carrick/commit/24d9e0daaff25f0327177126b7cc7ff97ca2d600))
* **held:** the early check reads a socket emit against the listener's type ([#4766](https://github.com/carrick-tools/carrick/issues/4766)) ([e880455](https://github.com/carrick-tools/carrick/commit/e88045546f0ff70c0597e69063675701f5b0d628))
* **held:** the held compiler arms GraphQL resolver rows; early answer joins part 2 by label (L-G1b) ([#4684](https://github.com/carrick-tools/carrick/issues/4684)) ([b941486](https://github.com/carrick-tools/carrick/commit/b941486a022b696743152f4b0bc49cc37f38e0ac))
* **held:** the store query and join a socket early check will read (unwired) ([#4758](https://github.com/carrick-tools/carrick/issues/4758)) ([2fcff1e](https://github.com/carrick-tools/carrick/commit/2fcff1ece66b53ba13c62d838f6d57068d6e0423))
* **hook:** a dropped fact-line candidate saves its stop word ([#4607](https://github.com/carrick-tools/carrick/issues/4607)) ([67e3c51](https://github.com/carrick-tools/carrick/commit/67e3c513e038bc8428fb6bdbb6288cfb5612ddf1))
* **hook:** a similar row says which repo it is in and whether this machine has it ([#4549](https://github.com/carrick-tools/carrick/issues/4549)) ([fa0e0be](https://github.com/carrick-tools/carrick/commit/fa0e0be189ee06e2be9d05d14428de04407b7eee))
* **hook:** fact lines for shell writes and Write over a file, from git diff against HEAD ([#4010](https://github.com/carrick-tools/carrick/issues/4010)) ([3ac0557](https://github.com/carrick-tools/carrick/commit/3ac055713eddc334b4014bdea8091c55d7647419))
* **hooks:** a clean late answer for files Stop named is said once ([#3905](https://github.com/carrick-tools/carrick/issues/3905)) ([9e08384](https://github.com/carrick-tools/carrick/commit/9e08384ffea022074f90bbbfff66d7813cec4c5a))
* **hooks:** Grep, Glob and MCP calls carry late re-check answers ([#3908](https://github.com/carrick-tools/carrick/issues/3908)) ([5e65b22](https://github.com/carrick-tools/carrick/commit/5e65b226467d904de5f3becc344d75b09e34ac54))
* **hooks:** one entry with an early answer; the held lane deleted (B1) ([#4623](https://github.com/carrick-tools/carrick/issues/4623)) ([a98fc96](https://github.com/carrick-tools/carrick/commit/a98fc96cacc2301d0205b2cf576abeefe8b98a91))
* **hooks:** record each hook's run time; status shows p50/p90; session start names a slow hook ([#3900](https://github.com/carrick-tools/carrick/issues/3900)) ([6220782](https://github.com/carrick-tools/carrick/commit/6220782fb817b32e2f201677da59418de34ee022))
* **hooks:** state which index each part reads, and start the move on a new fact file (Refs [#3434](https://github.com/carrick-tools/carrick/issues/3434)) ([#4596](https://github.com/carrick-tools/carrick/issues/4596)) ([0b1db2c](https://github.com/carrick-tools/carrick/commit/0b1db2c562e96a7404397f8395691e27d364fa3f))
* **hooks:** the compiler engine's verdict rides part 2's late carrier (part 3 T9) ([#4564](https://github.com/carrick-tools/carrick/issues/4564)) ([6b888cd](https://github.com/carrick-tools/carrick/commit/6b888cda44975a7e0940dba3e173db3e1d2fc29d))
* **hook:** the edit lists the indexed functions a new function may already exist as ([#3490](https://github.com/carrick-tools/carrick/issues/3490) T2) ([#4364](https://github.com/carrick-tools/carrick/issues/4364)) ([d46726a](https://github.com/carrick-tools/carrick/commit/d46726a323b333a659ef232412eb04e294df7589))
* **hook:** the re-check confirms an early call item by its place ([#4769](https://github.com/carrick-tools/carrick/issues/4769)) ([d3af5f0](https://github.com/carrick-tools/carrick/commit/d3af5f021a5b3a964f013e32cb965eb8fc5d7719))
* **init:** a task skill new in a release reaches an existing install ([#4893](https://github.com/carrick-tools/carrick/issues/4893)) ([4e187ed](https://github.com/carrick-tools/carrick/commit/4e187edb487b372f0dad7e22197ad523bb044223))
* **init:** allow Carrick's MCP tools in the settings file that holds its hooks ([#4899](https://github.com/carrick-tools/carrick/issues/4899)) ([b9a5521](https://github.com/carrick-tools/carrick/commit/b9a5521db9f51b72d6c9e956e93fb30fe48f74ff))
* **init:** connect Codex to Carrick's MCP server with its own command ([#4901](https://github.com/carrick-tools/carrick/issues/4901)) ([cab49c8](https://github.com/carrick-tools/carrick/commit/cab49c8c9e96b6e24ce672e16e44fb97999b7bbc))
* **init:** keep init's own files out of git in a single repo ([#4888](https://github.com/carrick-tools/carrick/issues/4888)) ([b78881e](https://github.com/carrick-tools/carrick/commit/b78881e43b5864c3453e9f313d668d42cc240716))
* **init:** one line in AGENTS.md and CLAUDE.md, the rules in .carrick/RULES.md ([#5064](https://github.com/carrick-tools/carrick/issues/5064)) ([7200b40](https://github.com/carrick-tools/carrick/commit/7200b4016f913e63b0adbd79f79d52507e5ff948))
* **init:** set up only the coding agent this developer uses, and say what init writes, hides and allows ([#4984](https://github.com/carrick-tools/carrick/issues/4984)) ([e3da910](https://github.com/carrick-tools/carrick/commit/e3da91037efbaf96c249fe55ca8e8941c00b880d))
* **library-store:** ask bare Deno imports mapped to npm: packages ([#4070](https://github.com/carrick-tools/carrick/issues/4070)) ([#4111](https://github.com/carrick-tools/carrick/issues/4111)) ([7a788be](https://github.com/carrick-tools/carrick/commit/7a788be57dd8016ed2c168013ac2148e10baa9dc))
* **library-store:** honour a configured Deno lock path ([#4070](https://github.com/carrick-tools/carrick/issues/4070)) ([#4112](https://github.com/carrick-tools/carrick/issues/4112)) ([f45b94b](https://github.com/carrick-tools/carrick/commit/f45b94bd663c597dc8669260a20e042df44426a2))
* **library:** the library reader reads its name slot through the text reader (B10-3) ([#3853](https://github.com/carrick-tools/carrick/issues/3853)) ([c84b7b2](https://github.com/carrick-tools/carrick/commit/c84b7b279fe1145429c00a7f89e26d148a0c9bc3))
* **lister:** mark abstract construct signatures ([#4626](https://github.com/carrick-tools/carrick/issues/4626)) ([d1e7160](https://github.com/carrick-tools/carrick/commit/d1e71604e66641a006f27f9b075103ca7c6fd27a))
* **local-mode:** carrick held-programs prints each service's program init ([#4494](https://github.com/carrick-tools/carrick/issues/4494)) ([68ac82e](https://github.com/carrick-tools/carrick/commit/68ac82e4008de02549d0e08a144799c323fd8b65))
* **local-mode:** held-compiler daemon lifecycle (part 3 T5a) ([#4508](https://github.com/carrick-tools/carrick/issues/4508)) ([b4494e8](https://github.com/carrick-tools/carrick/commit/b4494e8b28f67f9d57ea6f4a6c080dc5267eec5b))
* **local-mode:** held-compiler request path (part 3 T5b) ([#4518](https://github.com/carrick-tools/carrick/issues/4518)) ([bd6f420](https://github.com/carrick-tools/carrick/commit/bd6f42083a86d0d40f2a59556d93233d1ab70b1f))
* **local-mode:** part 2 does not repeat a part-3 line (part 3 T7) ([#4557](https://github.com/carrick-tools/carrick/issues/4557)) ([6f026bc](https://github.com/carrick-tools/carrick/commit/6f026bc64033220335577663d6d3f092bab0cbe3))
* **local-mode:** the held compiler's line in the post-edit hook (part 3 T6) ([#4522](https://github.com/carrick-tools/carrick/issues/4522)) ([bde9f21](https://github.com/carrick-tools/carrick/commit/bde9f2115e08664a24f58230a7dad99b1522e99b))
* **local:** a hosted move rebuilds the local read model in the same run ([#4649](https://github.com/carrick-tools/carrick/issues/4649)) ([0ff143b](https://github.com/carrick-tools/carrick/commit/0ff143b226e269b3e973f4306f57d27f89b1a3a9))
* **matched-pass:** type each end of a carrick.matched/2 record (T-S1) ([#5057](https://github.com/carrick-tools/carrick/issues/5057)) ([54027a6](https://github.com/carrick-tools/carrick/commit/54027a6b2d0212a057c1eb678f262bd728525c1d))
* **matched:** the type stage and judge read a GraphQL field pair (SB4-1a) ([#5007](https://github.com/carrick-tools/carrick/issues/5007)) ([1589689](https://github.com/carrick-tools/carrick/commit/15896898c758443875d4b543da55324b8bddea04))
* **match:** one ranker for which indexed function a new function looks like ([#3490](https://github.com/carrick-tools/carrick/issues/3490) T1) ([#4351](https://github.com/carrick-tools/carrick/issues/4351)) ([d9f10e9](https://github.com/carrick-tools/carrick/commit/d9f10e955fb60b37e3dda6c2bb9060046869e09f))
* **match:** wasm SimilarRanker for find_similar ([#3490](https://github.com/carrick-tools/carrick/issues/3490) T5) ([#4424](https://github.com/carrick-tools/carrick/issues/4424)) ([cc6b809](https://github.com/carrick-tools/carrick/commit/cc6b809f5d97d7aad0182f38deff9f84c5c9aa50))
* **model_carry:** carry an edited file's GraphQL, pub/sub and dispatch rows ([#4713](https://github.com/carrick-tools/carrick/issues/4713)) ([af33a43](https://github.com/carrick-tools/carrick/commit/af33a43eca3c1b6849136aa73a976cb3fae1b1b6))
* **npm:** a Read answers from the fact file (T5) ([#4131](https://github.com/carrick-tools/carrick/issues/4131)) ([f9e62fe](https://github.com/carrick-tools/carrick/commit/f9e62fee1ff77ac79113137414aaec003836dc79))
* **npm:** at most three fact lines per action (T2) ([#4130](https://github.com/carrick-tools/carrick/issues/4130)) ([fde9af9](https://github.com/carrick-tools/carrick/commit/fde9af9e38574bd9ca3b1679cc523bb974acd601))
* **npm:** callers, same-name and package fact lines at edit time ([#4016](https://github.com/carrick-tools/carrick/issues/4016)) ([c2bacb1](https://github.com/carrick-tools/carrick/commit/c2bacb11cc60db8a58e11f96083317c32bf67b02))
* **npm:** chain line (Edit and Read) names every other-service caller with its expected type ([#5044](https://github.com/carrick-tools/carrick/issues/5044)) ([a03c20c](https://github.com/carrick-tools/carrick/commit/a03c20c1e58aff8e2d0af69c7efb3ea6fe0f9484))
* **npm:** chain line behind CARRICK_CHAIN_LINES (chain rows N3) ([#4261](https://github.com/carrick-tools/carrick/issues/4261)) ([1478dfe](https://github.com/carrick-tools/carrick/commit/1478dfe3aafbef1fc8e6ace134ea429500dad663))
* **npm:** edit-time fact lines from a local fact file ([#3974](https://github.com/carrick-tools/carrick/issues/3974)) ([3b4dd93](https://github.com/carrick-tools/carrick/commit/3b4dd93e9d9fa8dcc7995fff3fcd730c454eafb0))
* **npm:** edit-time fact lines show possible pairs a model found ([#4990](https://github.com/carrick-tools/carrick/issues/4990)) ([c496f79](https://github.com/carrick-tools/carrick/commit/c496f7968c2dd539c92c0b31947e897bc82e25de))
* **npm:** fact lines are on by default; CARRICK_FACT_LINES=0 turns them off ([#4132](https://github.com/carrick-tools/carrick/issues/4132)) ([f880b94](https://github.com/carrick-tools/carrick/commit/f880b940540cac4ab38524017c8ea3400e6961c8))
* **npm:** send daily hook usage counts after a one-time notice ([#5084](https://github.com/carrick-tools/carrick/issues/5084)) ([63fea6f](https://github.com/carrick-tools/carrick/commit/63fea6f79f0a4b924d2e949da3bce3dcfccae003))
* **npm:** with a fact file, the edit hook prints at once and queues the probe's work (T12-2) ([#4129](https://github.com/carrick-tools/carrick/issues/4129)) ([c70da0a](https://github.com/carrick-tools/carrick/commit/c70da0ae8a3ff245b37ed40fc91b3b23c97de639))
* **possible-calls:** a lead lists every end its call reaches ([#3838](https://github.com/carrick-tools/carrick/issues/3838)) ([c7aedc9](https://github.com/carrick-tools/carrick/commit/c7aedc9e1c1b18682f1b202d0814cf9546bd46cb))
* **pr-result:** count edited-file rows a no-model carry did not carry (carrick[#4768](https://github.com/carrick-tools/carrick/issues/4768)) ([#4787](https://github.com/carrick-tools/carrick/issues/4787)) ([a41d0d6](https://github.com/carrick-tools/carrick/commit/a41d0d6ed433fc15966a8e52f616e44e26b5c8a9))
* **recheck:** one "this service's copy is current" rule for both checks ([#4634](https://github.com/carrick-tools/carrick/issues/4634)) ([02ae5c2](https://github.com/carrick-tools/carrick/commit/02ae5c2050c93566ae8616f4d96875dd0d3de0ae))
* **release:** ship the type reasons list with the pinned matcher ([#4231](https://github.com/carrick-tools/carrick/issues/4231) T2b) ([#4317](https://github.com/carrick-tools/carrick/issues/4317)) ([e72406c](https://github.com/carrick-tools/carrick/commit/e72406c9353e8485a8ebe95ebd6deff892fc0f0f))
* **request-summary:** a URL builder that only calls a method on its query local is still a builder (C11 T2) ([#3903](https://github.com/carrick-tools/carrick/issues/3903)) ([993986f](https://github.com/carrick-tools/carrick/commit/993986ffdc1ceee1a269871ae2254f5a17d8c6f6))
* **request-summary:** read a key no spread source writes as absent (R-SP) ([#3856](https://github.com/carrick-tools/carrick/issues/3856)) ([958ea04](https://github.com/carrick-tools/carrick/commit/958ea04ebc5b2b9aa3d06b649bad7a3c321b186a))
* **request-summary:** the instance walk keeps own-factory calls (QW-2a) ([#4579](https://github.com/carrick-tools/carrick/issues/4579)) ([6e31c24](https://github.com/carrick-tools/carrick/commit/6e31c24dd20d3020aa0b4cde364dfcfe56c2d684))
* **resolve:** a destructured options key with a default is the caller's key, else the default ([#3608](https://github.com/carrick-tools/carrick/issues/3608) T1) ([#3623](https://github.com/carrick-tools/carrick/issues/3623)) ([1c6306e](https://github.com/carrick-tools/carrick/commit/1c6306e110b31cf403fa154c1f13bf12f8ddd950))
* save non-budget unchecked library checks as label_unchecked ([#4162](https://github.com/carrick-tools/carrick/issues/4162)) ([#4169](https://github.com/carrick-tools/carrick/issues/4169)) ([4934ee9](https://github.com/carrick-tools/carrick/commit/4934ee93d926e0084a61af26d79e15eea165b12a))
* **scan:** a client made on an env base the repo serves makes that base internal ([#4846](https://github.com/carrick-tools/carrick/issues/4846)) ([8ad1135](https://github.com/carrick-tools/carrick/commit/8ad113523d938afb6661f7e167a6f3742f9f6d5f))
* **scan:** count rows an edited file did not carry, per reason ([#4749](https://github.com/carrick-tools/carrick/issues/4749)) ([#4765](https://github.com/carrick-tools/carrick/issues/4765)) ([2364e48](https://github.com/carrick-tools/carrick/commit/2364e48610a991da3e5fbb5ddf3c19d3ae1ef51b))
* **scanner:** a key read off a loop head over a stated list of objects is each element's ([#4266](https://github.com/carrick-tools/carrick/issues/4266)) ([#4323](https://github.com/carrick-tools/carrick/issues/4323)) ([a298624](https://github.com/carrick-tools/carrick/commit/a29862466a4433d57486111a948f95d1664bd3e3))
* **scanner:** a producer entry stores each value its answer read ([#4244](https://github.com/carrick-tools/carrick/issues/4244) T3b) ([#4342](https://github.com/carrick-tools/carrick/issues/4342)) ([571177c](https://github.com/carrick-tools/carrick/commit/571177c22bae86611454f78d6df6e137f32a6a2d))
* **scanner:** a route registered in a loop over a stated list is one route per element ([#2093](https://github.com/carrick-tools/carrick/issues/2093) T1) ([#4251](https://github.com/carrick-tools/carrick/issues/4251)) ([acb866d](https://github.com/carrick-tools/carrick/commit/acb866d838e7d05a5a3f67cac3aa6555fad3ae1f))
* **scanner:** a socket event in a loop over a stated list is one row per element ([#4245](https://github.com/carrick-tools/carrick/issues/4245), socket half) ([#4326](https://github.com/carrick-tools/carrick/issues/4326)) ([b3d0183](https://github.com/carrick-tools/carrick/commit/b3d0183e51075fa6b5dd68a3b5fd84a0ce7d64c6))
* **scanner:** a written let holds, at each read, only the writes that reach it ([#3679](https://github.com/carrick-tools/carrick/issues/3679) S8 T1) ([#4109](https://github.com/carrick-tools/carrick/issues/4109)) ([08b75f1](https://github.com/carrick-tools/carrick/commit/08b75f11a598c87c6ef25143b7d0afcd2fde5036))
* **scanner:** an unserved procedure route is saved with the walk's own reason ([#3929](https://github.com/carrick-tools/carrick/issues/3929)) ([28d3797](https://github.com/carrick-tools/carrick/commit/28d3797af2190b776176d7487c0a8cb4423848ce))
* **scanner:** empty similar list when the best row scores under 0.30 ([#4551](https://github.com/carrick-tools/carrick/issues/4551)) ([f2f1b26](https://github.com/carrick-tools/carrick/commit/f2f1b26c1034ae3cce883801d6a166037d79859b))
* **scanner:** keep position rows for the cloud runner when it asks (L8) ([#5004](https://github.com/carrick-tools/carrick/issues/5004)) ([ec5c9e5](https://github.com/carrick-tools/carrick/commit/ec5c9e5eebfd6dfeb51a3f9059f39b50314ab067))
* **scanner:** one pass stores the declared home of every type entry ([#2148](https://github.com/carrick-tools/carrick/issues/2148) H2) ([#4385](https://github.com/carrick-tools/carrick/issues/4385)) ([cf60ac2](https://github.com/carrick-tools/carrick/commit/cf60ac22a7ad29cc3ae041bab8737c97145c377d))
* **scanner:** PR result counts pairs main compared that this run could not ([#4008](https://github.com/carrick-tools/carrick/issues/4008)) ([c6a1624](https://github.com/carrick-tools/carrick/commit/c6a162427f08ce3ecff09ae4f8483a180e4b5d99))
* **scanner:** read a graphql make's mount into Decided::graphql_mounts (S2b-1) ([#4068](https://github.com/carrick-tools/carrick/issues/4068)) ([76e4938](https://github.com/carrick-tools/carrick/commit/76e493857187368dc1fea345926e4005b13615bf))
* **scanner:** save a call made through a listed client into a never-asked package as package_unmatched ([#4839](https://github.com/carrick-tools/carrick/issues/4839)) ([ab0cfc6](https://github.com/carrick-tools/carrick/commit/ab0cfc6e7e8a1f8edc3a9c2ea4b846266badbd27))
* **scanner:** save handler_not_located on a GraphQL root field no reader places ([#3989](https://github.com/carrick-tools/carrick/issues/3989)) ([#4168](https://github.com/carrick-tools/carrick/issues/4168)) ([b5de43a](https://github.com/carrick-tools/carrick/commit/b5de43a1499b140e79767d56f26c2e103ffcb899))
* **scanner:** state functions served one per folder as fact rows (named-function P1) ([#4829](https://github.com/carrick-tools/carrick/issues/4829)) ([cf6c332](https://github.com/carrick-tools/carrick/commit/cf6c33273c3cce103ff3f77acb6df3f34142c8c6))
* **scanner:** the engine pass over a model's pairs (__matched-pass) ([#4986](https://github.com/carrick-tools/carrick/issues/4986)) ([d46b627](https://github.com/carrick-tools/carrick/commit/d46b627557a4abd5a82c51c9d75045c85b7318a4))
* **scanner:** the text reader reads block and nested locals ([#3794](https://github.com/carrick-tools/carrick/issues/3794) T2) ([#3835](https://github.com/carrick-tools/carrick/issues/3835)) ([aa6f3df](https://github.com/carrick-tools/carrick/commit/aa6f3df10bb08afc547350d44642f000c59624a9))
* **scanner:** the value readers read block entries and functions declared in a body ([#3794](https://github.com/carrick-tools/carrick/issues/3794) T3) ([#3837](https://github.com/carrick-tools/carrick/issues/3837)) ([6061b1f](https://github.com/carrick-tools/carrick/commit/6061b1f08640a4e8de68c5d0b90322766c4b75df))
* **scan:** read path-less mounts, handle mounts and pass-through members (K1b) ([#3955](https://github.com/carrick-tools/carrick/issues/3955)) ([292399d](https://github.com/carrick-tools/carrick/commit/292399d58338d60d44ae3c917d32120859d820a8))
* **scan:** say which local stage a service's analysis is in ([#3906](https://github.com/carrick-tools/carrick/issues/3906)) ([b0e1357](https://github.com/carrick-tools/carrick/commit/b0e1357aedbcece59b22944fb58a62d09a8414f4))
* **sidecar:** every untyped manifest entry says why ([#3995](https://github.com/carrick-tools/carrick/issues/3995) T1) ([#4021](https://github.com/carrick-tools/carrick/issues/4021)) ([38f07bd](https://github.com/carrick-tools/carrick/commit/38f07bdf5eddca34301530dcbdf1cf808a163c26))
* **sidecar:** one list of type reasons, read by the engine and Rust (carrick[#4231](https://github.com/carrick-tools/carrick/issues/4231)) ([#4313](https://github.com/carrick-tools/carrick/issues/4313)) ([6a24210](https://github.com/carrick-tools/carrick/commit/6a24210f74fda3da45c0c819886e6dd0058948a3))
* **sidecar:** the compiler engine names why an untyped alias is untyped ([#3995](https://github.com/carrick-tools/carrick/issues/3995) T2) ([#4027](https://github.com/carrick-tools/carrick/issues/4027)) ([53ad13f](https://github.com/carrick-tools/carrick/commit/53ad13f158730b185f694e5830a615a01bd1c096))
* **sidecar:** type stage and judge over a given list of call-to-server pairs ([#4977](https://github.com/carrick-tools/carrick/issues/4977)) ([129157b](https://github.com/carrick-tools/carrick/commit/129157be66f735605066ad5ac17bead4c9931596))
* **sidecar:** word a sent type wider than the expected one (open leaf note) ([#4685](https://github.com/carrick-tools/carrick/issues/4685)) ([#4692](https://github.com/carrick-tools/carrick/issues/4692)) ([3e7e2dd](https://github.com/carrick-tools/carrick/commit/3e7e2dd1718975205a4dc065383aa2a47805577f))
* **skills:** census v2 and the carrick-audit task skill ([#4822](https://github.com/carrick-tools/carrick/issues/4822)) ([41774f7](https://github.com/carrick-tools/carrick/commit/41774f74a042014091d26eca1c4cc60bcff7f180))
* **types:** add bound_by_callers and body_member_undecided reason words (S0) ([#4234](https://github.com/carrick-tools/carrick/issues/4234)) ([d8997ac](https://github.com/carrick-tools/carrick/commit/d8997ac1399522fb31e566ed425d46b15ea575f1))
* **types:** the compiler engine names the nodes each answer read ([#4244](https://github.com/carrick-tools/carrick/issues/4244) T3a) ([#4302](https://github.com/carrick-tools/carrick/issues/4302)) ([d8a32f3](https://github.com/carrick-tools/carrick/commit/d8a32f37dc0ce0e8c75b710bc64b222be8abdd3c))
* **types:** the compiler engine writes the package alias a receiver is declared as ([#3931](https://github.com/carrick-tools/carrick/issues/3931)) ([b6bc4bd](https://github.com/carrick-tools/carrick/commit/b6bc4bd1ba42b53d0da56ccc45c93aa692ab4b5c))
* **unread-sites:** cap by whole files and name the files it cut ([#3688](https://github.com/carrick-tools/carrick/issues/3688) U7) ([#3960](https://github.com/carrick-tools/carrick/issues/3960)) ([482d82e](https://github.com/carrick-tools/carrick/commit/482d82ef8b7df89e490b78486f84c59b306b2fc8))


### Bug Fixes

* "called from N other files" counts calls written at the top of a file or in a callback ([#5050](https://github.com/carrick-tools/carrick/issues/5050)) ([988391b](https://github.com/carrick-tools/carrick/commit/988391b7843ffdeccbc36a316e9b8cbcb3c2c6eb)), closes [#5041](https://github.com/carrick-tools/carrick/issues/5041)
* a .carrick folder with no index is not a workspace, and the Deno read writes nothing into a service folder ([#5028](https://github.com/carrick-tools/carrick/issues/5028)) ([ef06eb8](https://github.com/carrick-tools/carrick/commit/ef06eb89bfb64e62113da666662a3102d16a1c9b))
* a blob without imported_handlers reads (carrick[#4253](https://github.com/carrick-tools/carrick/issues/4253) step 1) ([#4284](https://github.com/carrick-tools/carrick/issues/4284)) ([c7e66c3](https://github.com/carrick-tools/carrick/commit/c7e66c38a7bdc21a37992d5fd780f6b62cb30fe9))
* a call that writes no body argument states no_request_body from that fact ([#4165](https://github.com/carrick-tools/carrick/issues/4165)) ([#4233](https://github.com/carrick-tools/carrick/issues/4233)) ([3e48c0c](https://github.com/carrick-tools/carrick/commit/3e48c0ca852c3956695ef58f0df8c38602750325))
* a checkout whose folder name differs from the repo's gets its compiler engine and fact lines (origin match) ([#5027](https://github.com/carrick-tools/carrick/issues/5027)) ([f1ed11d](https://github.com/carrick-tools/carrick/commit/f1ed11de3be2872bbf9bf0d4690a0ab945149293))
* a closed options literal below the deciding call states the body key unwritten ([#4294](https://github.com/carrick-tools/carrick/issues/4294)) ([#4332](https://github.com/carrick-tools/carrick/issues/4332)) ([ea19630](https://github.com/carrick-tools/carrick/commit/ea1963088f6d7de9fb2cbea9a6ac786e833a9a47))
* a failed main side counts the removals it could not check ([#4292](https://github.com/carrick-tools/carrick/issues/4292) T3) ([#4353](https://github.com/carrick-tools/carrick/issues/4353)) ([65c4579](https://github.com/carrick-tools/carrick/commit/65c4579f7292dd18d3d67b989208bd49fec436fa))
* a file in a git worktree is never judged by the main checkout's compiler engine, and the session is told once ([#5040](https://github.com/carrick-tools/carrick/issues/5040)) ([b28495b](https://github.com/carrick-tools/carrick/commit/b28495b40035d280e15299b2d014443926b8d537))
* a generic function's own row answers bound_by_callers ([#4164](https://github.com/carrick-tools/carrick/issues/4164), [#4201](https://github.com/carrick-tools/carrick/issues/4201)) ([#4241](https://github.com/carrick-tools/carrick/issues/4241)) ([214ef37](https://github.com/carrick-tools/carrick/commit/214ef375b7987f43320876b6319df95f50f55d47))
* a GET call that sends no body states no_request_body, not not_located ([#4163](https://github.com/carrick-tools/carrick/issues/4163)) ([e7b2c5f](https://github.com/carrick-tools/carrick/commit/e7b2c5f263fc43a913e8ea8292e5f7fc4c70622d))
* a hand-back caller gets one response type whoever owns its row ([#4196](https://github.com/carrick-tools/carrick/issues/4196)) ([#4209](https://github.com/carrick-tools/carrick/issues/4209)) ([271ef75](https://github.com/carrick-tools/carrick/commit/271ef7504e4aff2c0615054c37ef8cf81cdfd69e))
* a key carried through a parameter its function writes onto is not stated unwritten ([#4329](https://github.com/carrick-tools/carrick/issues/4329)) ([9aadf47](https://github.com/carrick-tools/carrick/commit/9aadf474b369b4116c935c422e6e85e8c0b3c875))
* a re-check names a stale service only when it pairs with or reads the edited file ([#5061](https://github.com/carrick-tools/carrick/issues/5061)) ([775f80b](https://github.com/carrick-tools/carrick/commit/775f80bc8475be05f6056da9b51f20dbfa5f8964))
* a re-check started in a git worktree records its budget miss under that worktree, not the main checkout ([#5049](https://github.com/carrick-tools/carrick/issues/5049)) ([1401c88](https://github.com/carrick-tools/carrick/commit/1401c88a04c410402982d1b06de734b88e9389e0))
* a registration's request body follows the member read off a cast ([#4212](https://github.com/carrick-tools/carrick/issues/4212)) ([#4236](https://github.com/carrick-tools/carrick/issues/4236)) ([454357b](https://github.com/carrick-tools/carrick/commit/454357b542e5a5b112fa087fd45490efacf97f22))
* a route the model names at a factory call stands at the registration on its line ([#4271](https://github.com/carrick-tools/carrick/issues/4271)) ([#4316](https://github.com/carrick-tools/carrick/issues/4316)) ([54a0964](https://github.com/carrick-tools/carrick/commit/54a0964db516f2ddc03df02921942b6b13919421))
* a route the receiver trace writes asks for its response type ([#4097](https://github.com/carrick-tools/carrick/issues/4097)) ([0911780](https://github.com/carrick-tools/carrick/commit/0911780356977d04702c688ce162c04a7df23ab1))
* a through site's request type is the body its wrapper builds ([#4128](https://github.com/carrick-tools/carrick/issues/4128)) ([#4156](https://github.com/carrick-tools/carrick/issues/4156)) ([9900e5a](https://github.com/carrick-tools/carrick/commit/9900e5a481902bad6302e3d5eaf0bb8468156bc7))
* a walk that wrote no rows is stated on the boundary ([#4247](https://github.com/carrick-tools/carrick/issues/4247)) ([#4267](https://github.com/carrick-tools/carrick/issues/4267)) ([1ab9572](https://github.com/carrick-tools/carrick/commit/1ab957281c0b2a05d2fce015169c5a76d7da8fd6))
* an edit made while the compiler engine starts is checked once it is ready ([#5031](https://github.com/carrick-tools/carrick/issues/5031)) ([a503a1d](https://github.com/carrick-tools/carrick/commit/a503a1d498520fe8f61380fd6a778cb0c61acbdd))
* boundary unread and model lines say what the count is ([#5025](https://github.com/carrick-tools/carrick/issues/5025)) ([01bfb9c](https://github.com/carrick-tools/carrick/commit/01bfb9cd1b71aec86d6f5f73040af3b45f94baa6))
* **boundary:** write the retired literal fields again, and check older releases read every blob ([#3894](https://github.com/carrick-tools/carrick/issues/3894)) ([4c9afbb](https://github.com/carrick-tools/carrick/commit/4c9afbbcdc35e44bcbf12d5bf68f41e98aa67252))
* **call-through:** settle the fact through-row with the call-through walk ([#4078](https://github.com/carrick-tools/carrick/issues/4078)) ([#4087](https://github.com/carrick-tools/carrick/issues/4087)) ([d19beef](https://github.com/carrick-tools/carrick/commit/d19beefc30fc4bb625eb83c365549687ee80a772))
* callers of a removed param route held by a literal sibling are a lost pairing ([#4303](https://github.com/carrick-tools/carrick/issues/4303)) ([c6d22cc](https://github.com/carrick-tools/carrick/commit/c6d22ccc322b2803aa09703eee23dfc07820eca8))
* callers the summaries do not compose are checked against their fact rows ([#4127](https://github.com/carrick-tools/carrick/issues/4127)) ([#4150](https://github.com/carrick-tools/carrick/issues/4150)) ([bd5c3e8](https://github.com/carrick-tools/carrick/commit/bd5c3e8193512a46ac9464e28eaf8616e0efd717))
* **capture:** an unanswered route request takes the unknown placeholder, never the registration call's type (closes [#4204](https://github.com/carrick-tools/carrick/issues/4204), [#4079](https://github.com/carrick-tools/carrick/issues/4079)) ([#4211](https://github.com/carrick-tools/carrick/issues/4211)) ([b98661f](https://github.com/carrick-tools/carrick/commit/b98661f9cda2958c12c3a3e0c701a59c6355c6a8))
* **capture:** import a printed package type from its bare specifier ([#1855](https://github.com/carrick-tools/carrick/issues/1855)) ([#4666](https://github.com/carrick-tools/carrick/issues/4666)) ([856e4bb](https://github.com/carrick-tools/carrick/commit/856e4bb59cedddff01f404bc75e48b98cf560376))
* carrick init downloads the fact file, and a file read before it lands gets its fact lines at the next hook ([#5058](https://github.com/carrick-tools/carrick/issues/5058)) ([a9c1300](https://github.com/carrick-tools/carrick/commit/a9c1300610066efffba45cee00895f123d618882))
* **change-scope:** the root path resolves to the empty relative path ([#4569](https://github.com/carrick-tools/carrick/issues/4569)) ([#4577](https://github.com/carrick-tools/carrick/issues/4577)) ([4099bfe](https://github.com/carrick-tools/carrick/commit/4099bfea3170a634711a0ea64e6adf256f2fcb47))
* **check:** a library mark on a carried service no longer refuses the re-check ([#4811](https://github.com/carrick-tools/carrick/issues/4811)) ([04935be](https://github.com/carrick-tools/carrick/commit/04935becb556bdb96643f22f02808cefd39a0a13))
* **check:** an edit in a repo below its git top is read by its service ([#4390](https://github.com/carrick-tools/carrick/issues/4390)) ([#4407](https://github.com/carrick-tools/carrick/issues/4407)) ([ae4c828](https://github.com/carrick-tools/carrick/commit/ae4c828ca0c87d7ad4d1927e1828c669677b5867))
* **check:** an edited file in no service's directory is re-checked for the services that read it ([#4412](https://github.com/carrick-tools/carrick/issues/4412)) ([#4432](https://github.com/carrick-tools/carrick/issues/4432)) ([aeec991](https://github.com/carrick-tools/carrick/commit/aeec99127ed57b6f8c9ec7f49adeb7f1009d533b))
* **check:** check --changed checks a changed file in no service's roots that a service imports ([#4412](https://github.com/carrick-tools/carrick/issues/4412) T2) ([#4448](https://github.com/carrick-tools/carrick/issues/4448)) ([4f69af2](https://github.com/carrick-tools/carrick/commit/4f69af2a40be88cfcc1f791e1642f2bc92fcdc2f))
* **check:** read the matched answer's repo as the index's bare name ([#5005](https://github.com/carrick-tools/carrick/issues/5005)) ([605e228](https://github.com/carrick-tools/carrick/commit/605e2283404851ac3c139edc1cecadd3966dd65d))
* **check:** the edit probe never walks every service's imports ([#4034](https://github.com/carrick-tools/carrick/issues/4034)) ([#4392](https://github.com/carrick-tools/carrick/issues/4392)) ([7479437](https://github.com/carrick-tools/carrick/commit/74794379076791a1915c9a6723c2dbde446f787a))
* **ci:** clippy 1.100 needless_bool on main, lint toolchain pinned ([#4032](https://github.com/carrick-tools/carrick/issues/4032)) ([aed38ef](https://github.com/carrick-tools/carrick/commit/aed38ef78cb3c72e3b33d23468a5a666481f004a))
* **cloud-storage:** a sibling blob's unknown reason word is kept, not a failed read ([#3989](https://github.com/carrick-tools/carrick/issues/3989) S0) ([#4033](https://github.com/carrick-tools/carrick/issues/4033)) ([d904950](https://github.com/carrick-tools/carrick/commit/d904950553293cdfb661733eb6a7c9159f1ebf57))
* **compat:** a no-surface pair says why its types were lost and is not judged (LED-2) ([#3997](https://github.com/carrick-tools/carrick/issues/3997)) ([d8935d2](https://github.com/carrick-tools/carrick/commit/d8935d2c9fbc0d40859f5361a16dd9e056f6bf65))
* **compiler engine:** a call on an array or a promise is no route registration ([#4379](https://github.com/carrick-tools/carrick/issues/4379)) ([#4394](https://github.com/carrick-tools/carrick/issues/4394)) ([7b370bf](https://github.com/carrick-tools/carrick/commit/7b370bfa565fe6c411e2d19b3be960e38feb0339))
* **compiler engine:** a line-only ask reads the registration its route path names ([#4381](https://github.com/carrick-tools/carrick/issues/4381)) ([#4393](https://github.com/carrick-tools/carrick/issues/4393)) ([6db4bcb](https://github.com/carrick-tools/carrick/commit/6db4bcb54d685605df4ce183ee7eea33d453fbc8))
* **compiler engine:** a span at a registration reads its handler, never the call or its arguments ([#4080](https://github.com/carrick-tools/carrick/issues/4080)) ([#4276](https://github.com/carrick-tools/carrick/issues/4276)) ([7a43640](https://github.com/carrick-tools/carrick/commit/7a4364077a94143e6d49ddf45c04c881b2af61cc))
* **compiler engine:** an RPC procedure's wire form is unknown until its transformer is ([#4402](https://github.com/carrick-tools/carrick/issues/4402)) ([#4487](https://github.com/carrick-tools/carrick/issues/4487)) ([6a6c8b8](https://github.com/carrick-tools/carrick/commit/6a6c8b8b28e5008e81ad446c1b4a3c8384a86838))
* **compiler engine:** store an HTTP payload's sending side in JSON wire form ([#4280](https://github.com/carrick-tools/carrick/issues/4280)) ([d153b7a](https://github.com/carrick-tools/carrick/commit/d153b7a8b955f8784fd4b9c48a6a1332e2246bb1))
* **compiler engine:** the untrusted read bound admits the Deno npm packages the scan resolved ([#4076](https://github.com/carrick-tools/carrick/issues/4076)) ([#4086](https://github.com/carrick-tools/carrick/issues/4086)) ([2a2c4a7](https://github.com/carrick-tools/carrick/commit/2a2c4a7298de01c88878c5625b7affd892a2dbb0))
* **compiler engine:** verify an of-make on its instance receiver (T1, [#3534](https://github.com/carrick-tools/carrick/issues/3534)) ([#4512](https://github.com/carrick-tools/carrick/issues/4512)) ([9de3a79](https://github.com/carrick-tools/carrick/commit/9de3a79d840fc86f256a9ade44830735c840690f))
* **compiler-engine:** library verification asks a fresh process once when the engine died ([#3933](https://github.com/carrick-tools/carrick/issues/3933)) ([76a3a7a](https://github.com/carrick-tools/carrick/commit/76a3a7ae25466e6494aa90d97e78b67036f427ae))
* **compiler-engine:** load packages a TypeScript file only requires into the rows walk ([#3971](https://github.com/carrick-tools/carrick/issues/3971)) ([#3979](https://github.com/carrick-tools/carrick/issues/3979)) ([c47bd64](https://github.com/carrick-tools/carrick/commit/c47bd643b602662918b9da2caf73b97a77e7f21d))
* **compiler-engine:** the retype abstains when the stated type holds an enclosing type parameter ([#3897](https://github.com/carrick-tools/carrick/issues/3897)) ([#3927](https://github.com/carrick-tools/carrick/issues/3927)) ([5371be2](https://github.com/carrick-tools/carrick/commit/5371be229dab415e0ca31831978de1a3ff32a36c))
* customer text says compiler engine, not sidecar ([#4221](https://github.com/carrick-tools/carrick/issues/4221)) ([#4242](https://github.com/carrick-tools/carrick/issues/4242)) ([d72ec7d](https://github.com/carrick-tools/carrick/commit/d72ec7d6879efb6083a84bb68a3c89606fa66fec))
* **decided-sites:** a socket receive whose label states no handler reads it from the call ([#4740](https://github.com/carrick-tools/carrick/issues/4740)) ([4dec240](https://github.com/carrick-tools/carrick/commit/4dec2409fb0aee3a95a3a941c274820b4f926fbc))
* **decided-sites:** an op that runs the function it is handed is a runner on its member ([#3481](https://github.com/carrick-tools/carrick/issues/3481) T5) ([#4055](https://github.com/carrick-tools/carrick/issues/4055)) ([04a9a96](https://github.com/carrick-tools/carrick/commit/04a9a96c34a26dcece148ec1a3d2d512918d7123))
* **decided-sites:** maker-bound names read through the resolver's caller chain (B10-2c1) ([#4571](https://github.com/carrick-tools/carrick/issues/4571)) ([4d8e709](https://github.com/carrick-tools/carrick/commit/4d8e709999315cd5eb1072f870c6ce57855e7ab1))
* **decided-sites:** the site path's name walk reads the resolver's pieces (B10-2b) ([#4582](https://github.com/carrick-tools/carrick/issues/4582)) ([2105c57](https://github.com/carrick-tools/carrick/commit/2105c57b245f93870ef70ef2782fed4a2ff2eba5))
* **derive:** a workspace nested below the repo root adds its members as services ([#4967](https://github.com/carrick-tools/carrick/issues/4967)) ([2defa96](https://github.com/carrick-tools/carrick/commit/2defa9673bfd2f51806a0965d08f49f86cec1572))
* **derive:** derive a Deno app a workspace glob holds without a package.json ([#3972](https://github.com/carrick-tools/carrick/issues/3972)) ([fc4eed1](https://github.com/carrick-tools/carrick/commit/fc4eed1d183fadb6d298b180e3582ffd9be7a645))
* **discovery:** a call whose op check came back unchecked says unanswered ([#4473](https://github.com/carrick-tools/carrick/issues/4473)) ([#4490](https://github.com/carrick-tools/carrick/issues/4490)) ([e736781](https://github.com/carrick-tools/carrick/commit/e736781ce05b149f01d4158ed2f946efc986dc70))
* **discovery:** a client call of a procedure its router lacks stays a call row (S0) ([#3832](https://github.com/carrick-tools/carrick/issues/3832)) ([e7de652](https://github.com/carrick-tools/carrick/commit/e7de652caaddde5372b9a30f4e92f2c10e168203))
* **discovery:** a stop in a sibling's function beside an end is saved at the call ([#4474](https://github.com/carrick-tools/carrick/issues/4474)) ([#4504](https://github.com/carrick-tools/carrick/issues/4504)) ([34db18f](https://github.com/carrick-tools/carrick/commit/34db18f4cb7365559fdc1ced7460ab141c32dcb7))
* **discovery:** ask the verifier about a labelled member a re-exported class lands in ([#4882](https://github.com/carrick-tools/carrick/issues/4882)) ([66c768d](https://github.com/carrick-tools/carrick/commit/66c768da3aa8ebcb101f1b0a91932f4f801003b6))
* **discovery:** bound one top-level builder read at 50,000 steps ([#3766](https://github.com/carrick-tools/carrick/issues/3766)) ([#4813](https://github.com/carrick-tools/carrick/issues/4813)) ([a0008ef](https://github.com/carrick-tools/carrick/commit/a0008efb69bd89beeba49b53f334a169525894ff))
* **discovery:** the first answer's discovery reads the receiver trace ([#4077](https://github.com/carrick-tools/carrick/issues/4077)) ([#4101](https://github.com/carrick-tools/carrick/issues/4101)) ([345a5f9](https://github.com/carrick-tools/carrick/commit/345a5f9338bf139ae044078e369ad75f3cf29a07))
* **engine:** a death at the capture keeps a typed stored index too ([#4145](https://github.com/carrick-tools/carrick/issues/4145)) ([#4817](https://github.com/carrick-tools/carrick/issues/4817)) ([2993c0d](https://github.com/carrick-tools/carrick/commit/2993c0dc4aaeac45607d19d77ad26d12222dfcbe))
* **engine:** a held service keeps its stored position rows ([#4183](https://github.com/carrick-tools/carrick/issues/4183)) ([#4216](https://github.com/carrick-tools/carrick/issues/4216)) ([3df7728](https://github.com/carrick-tools/carrick/commit/3df7728c39ef17a786a9b20027f56d319a5919c8))
* **engine:** a late type loss keeps the stored typed index ([#3992](https://github.com/carrick-tools/carrick/issues/3992)) ([#4147](https://github.com/carrick-tools/carrick/issues/4147)) ([e26731e](https://github.com/carrick-tools/carrick/commit/e26731eb92860e34955a631367d43acef3d644a8))
* **engine:** a root abstain reason makes a manifest entry unknown ([#4307](https://github.com/carrick-tools/carrick/issues/4307)) ([83c9e57](https://github.com/carrick-tools/carrick/commit/83c9e57439c6e98eb4bf75dbc52b9c17369830fb))
* **engine:** exit only after stdout has drained ([#4683](https://github.com/carrick-tools/carrick/issues/4683)) ([d4c0261](https://github.com/carrick-tools/carrick/commit/d4c026107b92e7bf6cc2e840e5304d9045088702))
* **engine:** re-analyse a memory death under the service's cap at the run's cap in every mode ([#4180](https://github.com/carrick-tools/carrick/issues/4180)) ([#4182](https://github.com/carrick-tools/carrick/issues/4182)) ([fdd6aa2](https://github.com/carrick-tools/carrick/commit/fdd6aa2c1e76ced5ca1e36d1a33c775acec39097))
* **engine:** stamp the compiler engine build and refuse a stale one in a checkout ([#4141](https://github.com/carrick-tools/carrick/issues/4141)) ([0c529be](https://github.com/carrick-tools/carrick/commit/0c529befe4f273dae2bf6cc8179d46052e59d3cf))
* **engine:** the analysis's own library store ask runs on a task of its own ([#4810](https://github.com/carrick-tools/carrick/issues/4810)) ([#4815](https://github.com/carrick-tools/carrick/issues/4815)) ([118b752](https://github.com/carrick-tools/carrick/commit/118b752b16bc77fbd7beb5516fe035136383fbd4))
* **engine:** the workspace join takes each pair's stored outcome, so check --changed prints the retype's break ([#3884](https://github.com/carrick-tools/carrick/issues/3884)) ([#3899](https://github.com/carrick-tools/carrick/issues/3899)) ([e5cba2e](https://github.com/carrick-tools/carrick/commit/e5cba2e03c773df0a006819721cb441daf1955e3))
* **event-bus:** a pub/sub site the bus pass and the model both report is a stated row ([#4754](https://github.com/carrick-tools/carrick/issues/4754)) ([0b576df](https://github.com/carrick-tools/carrick/commit/0b576df3a739e2274b8cd7578cec0199b8cbce33))
* **fact layer:** save a message template's own call when no caller fills its hole ([#3784](https://github.com/carrick-tools/carrick/issues/3784)) ([#3983](https://github.com/carrick-tools/carrick/issues/3983)) ([002eab8](https://github.com/carrick-tools/carrick/commit/002eab80378a268bc4910ba7d8107c23f5b6dfbb))
* **facts:** a repo of several services is mapped by the refresh ([#4455](https://github.com/carrick-tools/carrick/issues/4455)) ([#4457](https://github.com/carrick-tools/carrick/issues/4457)) ([56b459d](https://github.com/carrick-tools/carrick/commit/56b459d67f5cbe3e9e03f39a86d577bad19f9d42))
* **facts:** read a regex inside a template substitution with the main lexer ([#4030](https://github.com/carrick-tools/carrick/issues/4030)) ([f528f37](https://github.com/carrick-tools/carrick/commit/f528f37ee0345d0bec7e8f01a4bac244282df446))
* **findings:** on_main wins over the candidate checks in the break answer ([#3895](https://github.com/carrick-tools/carrick/issues/3895)) ([#3904](https://github.com/carrick-tools/carrick/issues/3904)) ([45fd096](https://github.com/carrick-tools/carrick/commit/45fd0967f7dff86828502f3ce6bdf0ddee409df3))
* **formatter:** the delta flags a removal from marked rows only ([#4292](https://github.com/carrick-tools/carrick/issues/4292) T2) ([#4352](https://github.com/carrick-tools/carrick/issues/4352)) ([f904f6a](https://github.com/carrick-tools/carrick/commit/f904f6a18e7e872d02af95690df6b2aefec3c402))
* **graphql:** a break the PR's own schema diff proves is introduced, not main_types_unjudged ([#4682](https://github.com/carrick-tools/carrick/issues/4682)) ([97c50bb](https://github.com/carrick-tools/carrick/commit/97c50bbd5896b920e3ab1e9e8ce82fdf5ccb93f0)), closes [#4670](https://github.com/carrick-tools/carrick/issues/4670)
* **graphql:** a clean tree states unresolved_import and drops operations no call runs (R1, P1) ([#4738](https://github.com/carrick-tools/carrick/issues/4738)) ([fba6022](https://github.com/carrick-tools/carrick/commit/fba6022b1ff19e3c116575fe7da14f434e7413b0))
* **graphql:** a field the PR deletes from a printed schema is a certain break ([#4001](https://github.com/carrick-tools/carrick/issues/4001)) ([f50a60c](https://github.com/carrick-tools/carrick/commit/f50a60c6be0381d2c50f2526153188e0108b99ea))
* **graphql:** a selected field the PR retypes in a printed schema is a certain break ([#4019](https://github.com/carrick-tools/carrick/issues/4019)) ([600e8fe](https://github.com/carrick-tools/carrick/commit/600e8fef486efdb628d85082d2b5b1ec11cef87d))
* **graphql:** a walked schema's served verdict does not depend on service order ([#3663](https://github.com/carrick-tools/carrick/issues/3663)) ([#3888](https://github.com/carrick-tools/carrick/issues/3888)) ([75d6a28](https://github.com/carrick-tools/carrick/commit/75d6a28f26d69c068f7b9368d4130552b4445c1c))
* **graphql:** an enum read as a type that cannot hold a string is a break ([#4747](https://github.com/carrick-tools/carrick/issues/4747)) ([#4784](https://github.com/carrick-tools/carrick/issues/4784)) ([2e1f17b](https://github.com/carrick-tools/carrick/commit/2e1f17bf4868f87900f6cb8fe768c99dfbf31ef0))
* **graphql:** anchor a placed root field's type at its schema-keyed place ([#4733](https://github.com/carrick-tools/carrick/issues/4733)) ([0933f93](https://github.com/carrick-tools/carrick/commit/0933f93fb762948a1368d68056ccfda65adbc6e8))
* **graphql:** one GraphQL type table per service, read from the producer's root ([#4403](https://github.com/carrick-tools/carrick/issues/4403) T-B1) ([#4447](https://github.com/carrick-tools/carrick/issues/4447)) ([3f66716](https://github.com/carrick-tools/carrick/commit/3f6671690e7fcaf3e6df593de2414e19e8c3463f))
* **graphql:** place a call whose generated document import is absent at the operation its name states ([#4652](https://github.com/carrick-tools/carrick/issues/4652)) ([cfac480](https://github.com/carrick-tools/carrick/commit/cfac480e29cdafe507e8b17155fa788aaa5c99b4))
* **graphql:** place a schema producer on its field's name line ([#1295](https://github.com/carrick-tools/carrick/issues/1295)) ([#4000](https://github.com/carrick-tools/carrick/issues/4000)) ([65a8768](https://github.com/carrick-tools/carrick/commit/65a87688da9995e45e7c631466de7826b6013d42))
* **graphql:** place code-first root fields from the service's schema ([#1295](https://github.com/carrick-tools/carrick/issues/1295)) ([#3998](https://github.com/carrick-tools/carrick/issues/3998)) ([1e0fcdf](https://github.com/carrick-tools/carrick/commit/1e0fcdfeda5266db955c8c569dba3af116fb4c26))
* **held:** a caller type declared in a file the producer compiles is unarmed shared_home ([#4658](https://github.com/carrick-tools/carrick/issues/4658)) ([#4902](https://github.com/carrick-tools/carrick/issues/4902)) ([36ecfb4](https://github.com/carrick-tools/carrick/commit/36ecfb4bb99590f047d40f882b339111fdf5df50))
* **held:** a compiler break is said once, as the edit's that caused it ([#4728](https://github.com/carrick-tools/carrick/issues/4728)) ([#4895](https://github.com/carrick-tools/carrick/issues/4895)) ([a884b84](https://github.com/carrick-tools/carrick/commit/a884b846bbdbdd6dc6ff70ba491a910c1b109cef)), closes [#4742](https://github.com/carrick-tools/carrick/issues/4742)
* **held:** a service with no compiler gives back its memory slot ([#4889](https://github.com/carrick-tools/carrick/issues/4889)) ([717664c](https://github.com/carrick-tools/carrick/commit/717664c8cb056a1b38f0b1ea45feeb3d070b3c0d))
* **held:** an ask that finds no daemon starts one and says the check is starting ([#4939](https://github.com/carrick-tools/carrick/issues/4939)) ([#4942](https://github.com/carrick-tools/carrick/issues/4942)) ([d2db6c4](https://github.com/carrick-tools/carrick/commit/d2db6c47d79a68118734d21c5c3cd83c36ef971c))
* **held:** an early break names what this code sends and what the caller expects ([#4688](https://github.com/carrick-tools/carrick/issues/4688)) ([#4725](https://github.com/carrick-tools/carrick/issues/4725)) ([fa26145](https://github.com/carrick-tools/carrick/commit/fa2614527c2317815a3724e6feea4117c502bbd3))
* **held:** an early compiler line says which copy of the other side it read ([#4906](https://github.com/carrick-tools/carrick/issues/4906)) ([b2d2f82](https://github.com/carrick-tools/carrick/commit/b2d2f820a3d9597f510a2602432dee84c45c2fc6))
* **held:** arm the early check only under the judge's fit options; no absent-body drop on a response ([#4640](https://github.com/carrick-tools/carrick/issues/4640)) ([40a3ef5](https://github.com/carrick-tools/carrick/commit/40a3ef57d1216ad2fba17e7f9edfd9cc054e5e77))
* **held:** compiler memory rule (D8): budget a quarter of RAM, close above 1.5x settled size ([#4903](https://github.com/carrick-tools/carrick/issues/4903)) ([81ce7ce](https://github.com/carrick-tools/carrick/commit/81ce7ce23ad8307cf34aa606ba6bd446810cb87b))
* **held:** count a GraphQL row kept silent only by the declared fill as not checked ([#4940](https://github.com/carrick-tools/carrick/issues/4940) S1, S2) ([#4955](https://github.com/carrick-tools/carrick/issues/4955)) ([372b156](https://github.com/carrick-tools/carrick/commit/372b156fc4d438ff14e22c2945fe0f6d3ca323df))
* **held:** find_site places a value by its parent slot, not its old text ([#4556](https://github.com/carrick-tools/carrick/issues/4556)) ([#4558](https://github.com/carrick-tools/carrick/issues/4558)) ([fc37ebf](https://github.com/carrick-tools/carrick/commit/fc37ebf07aab3a114fdd8a6c458f9ae4abd30f68))
* **held:** start the engine on the next turn so the cold answer returns first ([#5014](https://github.com/carrick-tools/carrick/issues/5014)) ([#5015](https://github.com/carrick-tools/carrick/issues/5015)) ([113e57b](https://github.com/carrick-tools/carrick/commit/113e57b8ac7bec7356e0b3a714c0dc87c657d549))
* **held:** use a held pull only when it answers the text just sent ([#4890](https://github.com/carrick-tools/carrick/issues/4890)) ([8c3b04e](https://github.com/carrick-tools/carrick/commit/8c3b04e2ffb96c06142374bfe65b836ca5599b5a)), closes [#4884](https://github.com/carrick-tools/carrick/issues/4884)
* **hook:** a full re-check that ran nothing never retracts an early break ([#4678](https://github.com/carrick-tools/carrick/issues/4678)) ([607037c](https://github.com/carrick-tools/carrick/commit/607037c9411558251f89bdab6a26692d6e966e2a))
* **hook:** an ended sub-agent's late answers reach the main session once ([#4074](https://github.com/carrick-tools/carrick/issues/4074)) ([#4110](https://github.com/carrick-tools/carrick/issues/4110)) ([6d7a31b](https://github.com/carrick-tools/carrick/commit/6d7a31b580cebfd9b56dd0714b6525d1181d8fad))
* **hook:** key the session record on agent_id too, so a sub-agent's edits stay out of the parent's Stop ([#4009](https://github.com/carrick-tools/carrick/issues/4009)) ([80245d0](https://github.com/carrick-tools/carrick/commit/80245d0bc9242de12a1b8be821789ef4e76a72bc)), closes [#3965](https://github.com/carrick-tools/carrick/issues/3965)
* **hook:** print each dispatch case once, with its case, on a Read ([#3957](https://github.com/carrick-tools/carrick/issues/3957)) ([09bf99b](https://github.com/carrick-tools/carrick/commit/09bf99b9272168d8226d3d562ce7803c24b806b0))
* **hook:** reuse rows print on one line, cut with an ellipsis ([#4416](https://github.com/carrick-tools/carrick/issues/4416)) ([bb1265c](https://github.com/carrick-tools/carrick/commit/bb1265c48e321d90102b74eb468b67bab9f3ef3c))
* **hooks:** a sub-agent's edit takes the fact-file path like the main session's ([#4615](https://github.com/carrick-tools/carrick/issues/4615)) ([#4615](https://github.com/carrick-tools/carrick/issues/4615)) ([722f065](https://github.com/carrick-tools/carrick/commit/722f06523963659516f02b862db36dab30a16121))
* **hooks:** agent hooks find Carrick after a Node switch ([#4762](https://github.com/carrick-tools/carrick/issues/4762)) ([76581ff](https://github.com/carrick-tools/carrick/commit/76581ffd1b89c1389e18777968d3875464a3ac8a))
* **hooks:** fact lines off unless CARRICK_FACT_LINES=1 ([#4040](https://github.com/carrick-tools/carrick/issues/4040)) ([12deeba](https://github.com/carrick-tools/carrick/commit/12deeba39cc99e1fc0c2b17e6bb55f77bfff4aa9))
* **hooks:** print no unread-call lines in post-edit, late and Stop hooks ([#3932](https://github.com/carrick-tools/carrick/issues/3932)) ([#3976](https://github.com/carrick-tools/carrick/issues/3976)) ([c50401e](https://github.com/carrick-tools/carrick/commit/c50401eb0c40bf12496d8c74a87a21d455d21174))
* **hooks:** print the similar-function block in a fact-file edit's own result ([#4633](https://github.com/carrick-tools/carrick/issues/4633)) ([1c6accd](https://github.com/carrick-tools/carrick/commit/1c6accde7d5d18ae70380b17e90d85112c86ddbf)), closes [#4632](https://github.com/carrick-tools/carrick/issues/4632)
* **hooks:** Stop never waits; late answers ride the next hook event ([#3902](https://github.com/carrick-tools/carrick/issues/3902)) ([b912c77](https://github.com/carrick-tools/carrick/commit/b912c77f912139e2c78c4c21db98e5139e4d320c))
* **hooks:** the post-edit probe waits at most 600 ms ([#3907](https://github.com/carrick-tools/carrick/issues/3907)) ([3d25628](https://github.com/carrick-tools/carrick/commit/3d2562855a6a2422cc0c4aa8b1f659d2ed485433))
* **hook:** Stop counts a stated early break once and never contradicts it ([#4904](https://github.com/carrick-tools/carrick/issues/4904)) ([d072186](https://github.com/carrick-tools/carrick/commit/d072186a549b88de9e34c699c72b7850c7024d4d))
* **hook:** Stop says a clean named whole-change check once ([#4082](https://github.com/carrick-tools/carrick/issues/4082)) ([#4085](https://github.com/carrick-tools/carrick/issues/4085)) ([a29e6c6](https://github.com/carrick-tools/carrick/commit/a29e6c650feb39ceab2d239b28080e09c9b5670f))
* **hook:** Stop says nothing about a re-check still running ([#4413](https://github.com/carrick-tools/carrick/issues/4413)) ([c074807](https://github.com/carrick-tools/carrick/commit/c074807dc8b62a5f90a84d65bff62575c0239492))
* **hook:** the Bash hook writes a post-bash timing row through timed ([#4415](https://github.com/carrick-tools/carrick/issues/4415)) ([#4435](https://github.com/carrick-tools/carrick/issues/4435)) ([3ddaa91](https://github.com/carrick-tools/carrick/commit/3ddaa917eef527fda96ff7dc33270f60ea09bb85))
* **imported-member:** the name join drops a member the compiler says the call does not reach ([#4120](https://github.com/carrick-tools/carrick/issues/4120)) ([#4125](https://github.com/carrick-tools/carrick/issues/4125)) ([0241d40](https://github.com/carrick-tools/carrick/commit/0241d40fff371934ee802b3a80cef113e6c77946))
* **init:** a change in the index's counts alone never rewrites the rules section ([#4999](https://github.com/carrick-tools/carrick/issues/4999)) ([344d211](https://github.com/carrick-tools/carrick/commit/344d211a5a45cd078b9021aa600aab1f19831e66))
* **init:** init updates the Carrick files a team committed, so the commit it asks for exists ([#4979](https://github.com/carrick-tools/carrick/issues/4979)) ([5f72b63](https://github.com/carrick-tools/carrick/commit/5f72b63f19bbad39d47c6aa3c4d7ab8ceeb50346))
* **init:** rule 5 tells the agent each edit is checked in the background ([#5079](https://github.com/carrick-tools/carrick/issues/5079)) ([9722dab](https://github.com/carrick-tools/carrick/commit/9722dab6e0233ecc0cb431f7665cd2d6681684a6)), closes [#5076](https://github.com/carrick-tools/carrick/issues/5076)
* **init:** the exclude block keeps a running check's temporary files out of git status ([#4983](https://github.com/carrick-tools/carrick/issues/4983)) ([f85acde](https://github.com/carrick-tools/carrick/commit/f85acde9f3d0e7354cfa9b7aacb809fb8e44a9b5))
* **intents:** reuse a previous sentence only for the same function ([#5067](https://github.com/carrick-tools/carrick/issues/5067)) ([9ba3048](https://github.com/carrick-tools/carrick/commit/9ba30484ddb6fadeee0432cc328c498940e41611))
* **judge:** a field the served GraphQL schema declares and the record lacks reads unverifiable ([#4669](https://github.com/carrick-tools/carrick/issues/4669)) ([866a7e2](https://github.com/carrick-tools/carrick/commit/866a7e2e1d82c5ed5ff6bb9ec0da6bad4cd14e47))
* **library store:** unanswered packages are saved, and failures count only what the scan asked ([#4018](https://github.com/carrick-tools/carrick/issues/4018)) ([9cb3360](https://github.com/carrick-tools/carrick/commit/9cb3360ff179ba7c2829b4cf6f264463ed8780da))
* **library-claims:** save library sites with no verdict as unanswered unread sites (DS-V-2) ([#3952](https://github.com/carrick-tools/carrick/issues/3952)) ([7e77e41](https://github.com/carrick-tools/carrick/commit/7e77e41043815838b7f859fe73ab8b8f7af31ad8))
* **library-store:** ask and join Deno npm: specifiers ([#4070](https://github.com/carrick-tools/carrick/issues/4070), [#1722](https://github.com/carrick-tools/carrick/issues/1722)) ([#4098](https://github.com/carrick-tools/carrick/issues/4098)) ([eeef640](https://github.com/carrick-tools/carrick/commit/eeef64000f61556e160bd163938b5577628a0a62))
* **library:** save a decorated method no claim reads as no_op_claim ([#4821](https://github.com/carrick-tools/carrick/issues/4821)) ([c5cb722](https://github.com/carrick-tools/carrick/commit/c5cb722c3a137c80084133ffd3d48ccdda021dc3))
* **local-mode:** a re-check marks a verdict against a changed service in another repository ([#4837](https://github.com/carrick-tools/carrick/issues/4837)) ([731d4e5](https://github.com/carrick-tools/carrick/commit/731d4e5973ec258b5cbb58fbd53a6080f4add3a7)), closes [#4819](https://github.com/carrick-tools/carrick/issues/4819)
* **local-mode:** the edit hook states only what the re-check's judge stated ([#4716](https://github.com/carrick-tools/carrick/issues/4716)) ([c13c271](https://github.com/carrick-tools/carrick/commit/c13c2713a7465ce9e1083be4ec0227d07ab30617))
* **local-mode:** the re-check lists each operation once ([#4714](https://github.com/carrick-tools/carrick/issues/4714)) ([5bbecb3](https://github.com/carrick-tools/carrick/commit/5bbecb397b378bb9e73c65799e3c275b13bb8233))
* **local-mode:** withhold line numbers about files that differ from the index ([#4842](https://github.com/carrick-tools/carrick/issues/4842)) ([f148401](https://github.com/carrick-tools/carrick/commit/f14840139378339fb34343998ea9962a9eaa9e27))
* **local:** a re-scan with no compiler engine says the check did not run ([#4875](https://github.com/carrick-tools/carrick/issues/4875)) ([9de530b](https://github.com/carrick-tools/carrick/commit/9de530ba1cee9f474b4fbfb93d324cb677a42678))
* **local:** a rescan at the held commit replaces the local copy ([#4853](https://github.com/carrick-tools/carrick/issues/4853)) ([37e49e2](https://github.com/carrick-tools/carrick/commit/37e49e2eddbb34aafabf49ee92b564278931cf80))
* **local:** each repo's hosted copy moves on its own ([#4838](https://github.com/carrick-tools/carrick/issues/4838)) ([f1d2e72](https://github.com/carrick-tools/carrick/commit/f1d2e72d1523e2ebd079abe50cde0969edb162f5))
* **local:** say it when a repo's local copy is kept back, in one sentence (T2) ([#4845](https://github.com/carrick-tools/carrick/issues/4845)) ([957ca7e](https://github.com/carrick-tools/carrick/commit/957ca7eae585dacd3ecef35e8a3c49090df77bd4))
* **manifest:** a queue send with no stated scope types its payload at its request slot (T6b) ([#4625](https://github.com/carrick-tools/carrick/issues/4625)) ([f8becbc](https://github.com/carrick-tools/carrick/commit/f8becbca0a2ec76caf7a6be3f200121f265c3868))
* **manifest:** every socket emit site gets its own type entry and verdict ([#4780](https://github.com/carrick-tools/carrick/issues/4780)) ([1250d11](https://github.com/carrick-tools/carrick/commit/1250d11de3390a933967928637b4b8957999e535)), closes [#4779](https://github.com/carrick-tools/carrick/issues/4779)
* **match:** a call placeholder over a route literal loses the tie and cannot outvote the literals it confirms ([#4262](https://github.com/carrick-tools/carrick/issues/4262)) ([#4281](https://github.com/carrick-tools/carrick/issues/4281)) ([3f45eac](https://github.com/carrick-tools/carrick/commit/3f45eac081d1710838273865cbae21d84e1012ec))
* **match:** a named wildcard route is a catch-all ([#4205](https://github.com/carrick-tools/carrick/issues/4205)) ([#4240](https://github.com/carrick-tools/carrick/issues/4240)) ([6bf745c](https://github.com/carrick-tools/carrick/commit/6bf745c785bdc5932a550ad769cfda6c0c28dd84))
* **match:** a same-name row is moved first only if it is in the score top six ([#4548](https://github.com/carrick-tools/carrick/issues/4548)) ([e54fcee](https://github.com/carrick-tools/carrick/commit/e54fcee9a022567b7573a13da20b93cfd1b5aa6a))
* **match:** similar ranker breaks score ties by a total order ([#4411](https://github.com/carrick-tools/carrick/issues/4411)) ([cc48965](https://github.com/carrick-tools/carrick/commit/cc48965b676364fe0aa709c08a31bb5a57abfb2c))
* **npm:** a service with no rows asks for no engine admission and leaves no note ([#5008](https://github.com/carrick-tools/carrick/issues/5008)) ([#5009](https://github.com/carrick-tools/carrick/issues/5009)) ([1575896](https://github.com/carrick-tools/carrick/commit/1575896a5f403d760d3b2e4cd96d4fe91a96dbd6))
* **npm:** depend on @ts-morph/common with ts-morph's own range so yarn installs one copy ([#4719](https://github.com/carrick-tools/carrick/issues/4719)) ([#4722](https://github.com/carrick-tools/carrick/issues/4722)) ([30a952c](https://github.com/carrick-tools/carrick/commit/30a952c9527c7782e358216be8acd3cc4e3f0cf4))
* **npm:** never end a busy daemon of this build for a late hello ([#4991](https://github.com/carrick-tools/carrick/issues/4991)) ([#5006](https://github.com/carrick-tools/carrick/issues/5006)) ([a651f4e](https://github.com/carrick-tools/carrick/commit/a651f4eb2d0fcc9ba4b2ef4abb1e722773281b87))
* **npm:** the edit hook's source scan reads eleven more shapes ([#4279](https://github.com/carrick-tools/carrick/issues/4279)) ([2bccce9](https://github.com/carrick-tools/carrick/commit/2bccce924a19a535115eac3e2658b0028871dcff))
* **npm:** the edit hook's source scan reads JSX attribute elements, tag comments and generic get/set ([#4264](https://github.com/carrick-tools/carrick/issues/4264)) ([c41fcb6](https://github.com/carrick-tools/carrick/commit/c41fcb6e1f3799857ce794aa5f5f81eafe7ce393))
* **npm:** the hook says nothing for a deleted file the index holds no rows for ([#4287](https://github.com/carrick-tools/carrick/issues/4287)) ([8c6093f](https://github.com/carrick-tools/carrick/commit/8c6093fd32f9a5851f3d747a287eae471eb03bc2))
* **npm:** the hook's root is the one .carrick folder a check reads (carrick[#1534](https://github.com/carrick-tools/carrick/issues/1534)) ([#4593](https://github.com/carrick-tools/carrick/issues/4593)) ([af07dd7](https://github.com/carrick-tools/carrick/commit/af07dd7db525da343a8d0991a0972c5fa0667935))
* one row per operation at a call line (carrick[#3984](https://github.com/carrick-tools/carrick/issues/3984)) ([#4100](https://github.com/carrick-tools/carrick/issues/4100)) ([b10852a](https://github.com/carrick-tools/carrick/commit/b10852a635b2315f2962a7b729695c770a336861))
* **plugin:** the hook manifest registers what carrick init installs ([#4084](https://github.com/carrick-tools/carrick/issues/4084)) ([#4114](https://github.com/carrick-tools/carrick/issues/4114)) ([cc60ba1](https://github.com/carrick-tools/carrick/commit/cc60ba18fb9a60f74fc7ac6f48e8babd2700e6e6))
* **pr:** a removed HTTP route or procedure served by an unread registration the PR wrote is a candidate break row ([#3225](https://github.com/carrick-tools/carrick/issues/3225)) ([#4801](https://github.com/carrick-tools/carrick/issues/4801)) ([8bc98c9](https://github.com/carrick-tools/carrick/commit/8bc98c93f1a8c2b13773b0c1ad017b47a9a33fca))
* **pr:** a removed socket or pub/sub row served by an unread registration the PR wrote is a candidate ([#4756](https://github.com/carrick-tools/carrick/issues/4756)) ([aa8af6b](https://github.com/carrick-tools/carrick/commit/aa8af6bdb50e23a22e3b8505fcd16c78ed2eb827))
* **read-place:** a listener or subscriber entry stores the position of its message parameter ([#4751](https://github.com/carrick-tools/carrick/issues/4751)) ([d228d14](https://github.com/carrick-tools/carrick/commit/d228d1418c28e9bb9eb6c750d11291b03a99148d)), closes [#4677](https://github.com/carrick-tools/carrick/issues/4677)
* **recheck:** a socket or pub/sub mismatch states the sender's type as sent and the listener's as expected ([#4772](https://github.com/carrick-tools/carrick/issues/4772)) ([5e92394](https://github.com/carrick-tools/carrick/commit/5e923942397b30c7e13fc1ba1eb53a26d50f1b95))
* **recheck:** keep the walks of carried services the re-check's scan also writes ([#4620](https://github.com/carrick-tools/carrick/issues/4620)) ([c5a9f0d](https://github.com/carrick-tools/carrick/commit/c5a9f0d61ec2622de01f6baa4862113d096086fb))
* **recheck:** verdict against a changed, un-reread service says so ([#4773](https://github.com/carrick-tools/carrick/issues/4773)) ([#4818](https://github.com/carrick-tools/carrick/issues/4818)) ([7e43b6d](https://github.com/carrick-tools/carrick/commit/7e43b6d68c7ace9b6c5b7024bf9a4540c151bf6b))
* removed.service names the removed side's service (carrick[#4292](https://github.com/carrick-tools/carrick/issues/4292) T1) ([#4339](https://github.com/carrick-tools/carrick/issues/4339)) ([0dfe832](https://github.com/carrick-tools/carrick/commit/0dfe8324e7edf5384fbd2786de06965866a58e8a))
* **request_summary:** a name slot over a lost walk says walk_lost ([#4452](https://github.com/carrick-tools/carrick/issues/4452)) ([#4488](https://github.com/carrick-tools/carrick/issues/4488)) ([53dc916](https://github.com/carrick-tools/carrick/commit/53dc916b1831632b46d85353768e133a05b3d9c4))
* **request_summary:** one answerer for a body function's value ([#4613](https://github.com/carrick-tools/carrick/issues/4613)) ([d33763a](https://github.com/carrick-tools/carrick/commit/d33763af3514a94e418b22a4586622757e2d2add))
* **request-summary:** a base-path row at a line its callers state goes (carrick[#4531](https://github.com/carrick-tools/carrick/issues/4531)) ([#4589](https://github.com/carrick-tools/carrick/issues/4589)) ([bf7d5bf](https://github.com/carrick-tools/carrick/commit/bf7d5bf867d31358d2913a89d12bc4c0f6328630))
* **request-summary:** a maker-bound name decided in a sibling file is read there ([#4471](https://github.com/carrick-tools/carrick/issues/4471)) ([07fb340](https://github.com/carrick-tools/carrick/commit/07fb34047e58661ca4625f4735cc141b9464199a))
* **request-summary:** a two-row caller states its own request (carrick[#4532](https://github.com/carrick-tools/carrick/issues/4532)) ([#4606](https://github.com/carrick-tools/carrick/issues/4606)) ([9fd01e1](https://github.com/carrick-tools/carrick/commit/9fd01e14a43523dcad2ddade1f30cf0accfb0ec0))
* **request-summary:** a URL local of an unstated base and a parameter keeps its pieces ([#3780](https://github.com/carrick-tools/carrick/issues/3780)) ([fb11729](https://github.com/carrick-tools/carrick/commit/fb11729a1f70ff35077bd7147349ef6a08bf64d8))
* **request-summary:** a URL local written more than once is read one way per write ([#3833](https://github.com/carrick-tools/carrick/issues/3833)) ([f526b1d](https://github.com/carrick-tools/carrick/commit/f526b1d4fcf6267a2887f129fe1bca24482ad44a))
* **request-summary:** callers decide the parameter tests on the path to a request ([#4093](https://github.com/carrick-tools/carrick/issues/4093)) ([#4217](https://github.com/carrick-tools/carrick/issues/4217)) ([9a9d0b4](https://github.com/carrick-tools/carrick/commit/9a9d0b4e3a194eaf8f8856876ec9c7fa3c004a2f))
* **request-summary:** each spelling of a package asks its own maker (carrick[#4562](https://github.com/carrick-tools/carrick/issues/4562)) ([#4575](https://github.com/carrick-tools/carrick/issues/4575)) ([65a5fa7](https://github.com/carrick-tools/carrick/commit/65a5fa71b4b63a6a4f993c7c6bef9704ed140f26))
* **request-summary:** keep wrapper callers' sites beside a summary row (C11 T1) ([#3918](https://github.com/carrick-tools/carrick/issues/3918)) ([b7d1eed](https://github.com/carrick-tools/carrick/commit/b7d1eeda8889984e2649ed9b3878a0ee9b6a5b37))
* **request-summary:** never state value_never_bound for a parameter of a function run only through a value ([#4025](https://github.com/carrick-tools/carrick/issues/4025)) ([#4167](https://github.com/carrick-tools/carrick/issues/4167)) ([dfc7616](https://github.com/carrick-tools/carrick/commit/dfc7616adb3e34473a32cde2dc0a85d9dc84a6ce))
* **request-summary:** pooled maker values at two calls state the resolver's reason ([#4450](https://github.com/carrick-tools/carrick/issues/4450)) ([e4ffe0c](https://github.com/carrick-tools/carrick/commit/e4ffe0c022c635591a653fd07d9f354e1cff5982))
* **request-summary:** read new URL(input, base) by the URL standard in one reader ([#4124](https://github.com/carrick-tools/carrick/issues/4124)) ([#4152](https://github.com/carrick-tools/carrick/issues/4152)) ([925b085](https://github.com/carrick-tools/carrick/commit/925b0856492e63baff65a1c37bcbf874ddfe2661))
* **request-summary:** state a wrapper's open request once, at its callers ([#3961](https://github.com/carrick-tools/carrick/issues/3961)) ([#4003](https://github.com/carrick-tools/carrick/issues/4003)) ([f6b0daf](https://github.com/carrick-tools/carrick/commit/f6b0dafc6dc05af799ea0340b53b6fdb70502462))
* **request-summary:** the declaration ask covers the siblings' members (carrick[#4445](https://github.com/carrick-tools/carrick/issues/4445) T1) ([#4481](https://github.com/carrick-tools/carrick/issues/4481)) ([3c7e45e](https://github.com/carrick-tools/carrick/commit/3c7e45e91c812ca177ab49cea0f149ac5aacfcc0))
* save library sites read and dropped as unread sites ([#3947](https://github.com/carrick-tools/carrick/issues/3947), [#3946](https://github.com/carrick-tools/carrick/issues/3946)) ([#4146](https://github.com/carrick-tools/carrick/issues/4146)) ([93bb164](https://github.com/carrick-tools/carrick/commit/93bb164da627a58d083acc918d490685d486662d))
* **scan:** name the file a slow discovery step is on, at info ([#3766](https://github.com/carrick-tools/carrick/issues/3766)) ([#4812](https://github.com/carrick-tools/carrick/issues/4812)) ([7cc23bc](https://github.com/carrick-tools/carrick/commit/7cc23bc8e361282d3585d8c1b0166c675c9491fc))
* **scanner:** a call through a computed key on a library receiver is saved with its key's reason ([#4327](https://github.com/carrick-tools/carrick/issues/4327) T0) ([#4363](https://github.com/carrick-tools/carrick/issues/4363)) ([0bdc84d](https://github.com/carrick-tools/carrick/commit/0bdc84d8365d69d51f96a7ceb9a5fe44d73f3c4d))
* **scanner:** a callback parameter in a runner-run function stops as runs_by_library ([#3481](https://github.com/carrick-tools/carrick/issues/3481)) ([#4057](https://github.com/carrick-tools/carrick/issues/4057)) ([9b2f9bf](https://github.com/carrick-tools/carrick/commit/9b2f9bffa03984c276825d977fdb528aad4900c0))
* **scanner:** a choice handed to a callee that builds the message name is no whole name ([#4365](https://github.com/carrick-tools/carrick/issues/4365)) ([#4368](https://github.com/carrick-tools/carrick/issues/4368)) ([fc4fcad](https://github.com/carrick-tools/carrick/commit/fc4fcad18bd99cf162b2b4115b1b27d1c98384e5))
* **scanner:** a client procedure call whose router type does not resolve is saved unread ([#3847](https://github.com/carrick-tools/carrick/issues/3847)) ([#3975](https://github.com/carrick-tools/carrick/issues/3975)) ([e878c31](https://github.com/carrick-tools/carrick/commit/e878c311c349809edbbaeb66df4804d4b9950815))
* **scanner:** a decorator route with an array of paths states one route per literal ([#3977](https://github.com/carrick-tools/carrick/issues/3977)) ([515bb33](https://github.com/carrick-tools/carrick/commit/515bb33ed4c7c273809fc9fae7d54cda27583308))
* **scanner:** a guard in a loop body drops the element it skips ([#4265](https://github.com/carrick-tools/carrick/issues/4265)) ([#4322](https://github.com/carrick-tools/carrick/issues/4322)) ([6d7b836](https://github.com/carrick-tools/carrick/commit/6d7b836b09599f05a38374f131a9fd8b54719105))
* **scanner:** a lead whose name is unread says why ([#4500](https://github.com/carrick-tools/carrick/issues/4500)) ([#4550](https://github.com/carrick-tools/carrick/issues/4550)) ([250738c](https://github.com/carrick-tools/carrick/commit/250738c6277439b27e9492e4a38ae84e050c95d4))
* **scanner:** a loop variable over a stated list is one message name per element ([#4245](https://github.com/carrick-tools/carrick/issues/4245)) ([#4388](https://github.com/carrick-tools/carrick/issues/4388)) ([fd82d6b](https://github.com/carrick-tools/carrick/commit/fd82d6b50f90dc27179bc2dbba5def3bebba1f9c))
* **scanner:** a lost walk's sites say walk_lost ([#4437](https://github.com/carrick-tools/carrick/issues/4437)) ([bb73df9](https://github.com/carrick-tools/carrick/commit/bb73df9bb73151e64b16376868d314a3ec230114))
* **scanner:** a maker-bound queue name in a loop is read at the maker ([#4245](https://github.com/carrick-tools/carrick/issues/4245) T3) ([#4406](https://github.com/carrick-tools/carrick/issues/4406)) ([ce93149](https://github.com/carrick-tools/carrick/commit/ce9314981769445279a46f06f208d69e46fabf98))
* **scanner:** a maker-decided site reads its response at the labelled call ([#4319](https://github.com/carrick-tools/carrick/issues/4319) T1) ([#4384](https://github.com/carrick-tools/carrick/issues/4384)) ([237a051](https://github.com/carrick-tools/carrick/commit/237a0518ce42a03ac37ee0a7b49923bee7058502))
* **scanner:** a model row over an unread URL states no relative base ([#4171](https://github.com/carrick-tools/carrick/issues/4171)) ([#4228](https://github.com/carrick-tools/carrick/issues/4228)) ([455c69a](https://github.com/carrick-tools/carrick/commit/455c69aa118e33cd061f768f232e3c1cc339fb14))
* **scanner:** a runner's slot is read through the argument's value ([#3481](https://github.com/carrick-tools/carrick/issues/3481) T1) ([#4058](https://github.com/carrick-tools/carrick/issues/4058)) ([685edc2](https://github.com/carrick-tools/carrick/commit/685edc26cedc0593b37f67220a9577d8e1bb537b))
* **scanner:** a send a sibling makes on a maker's value is saved as missed_inside ([#4445](https://github.com/carrick-tools/carrick/issues/4445) T2) ([#4476](https://github.com/carrick-tools/carrick/issues/4476)) ([a5a9c9a](https://github.com/carrick-tools/carrick/commit/a5a9c9a223e2398f614c4cfe19222f4d925e5da2))
* **scanner:** a subscription states no method unless its label does ([#4048](https://github.com/carrick-tools/carrick/issues/4048)) ([#4075](https://github.com/carrick-tools/carrick/issues/4075)) ([4d42636](https://github.com/carrick-tools/carrick/commit/4d42636844bd8db6e0b88dec06eb8e385dfe55d4))
* **scanner:** a summary row of a labelled send states the label's method ([#4373](https://github.com/carrick-tools/carrick/issues/4373) T1) ([#4408](https://github.com/carrick-tools/carrick/issues/4408)) ([7c4b817](https://github.com/carrick-tools/carrick/commit/7c4b817546afdfb7ab03e588f8dc27de95d349c2))
* **scanner:** an unfollowable import that names only a package contests no exported object ([#4831](https://github.com/carrick-tools/carrick/issues/4831)) ([fbe5cf2](https://github.com/carrick-tools/carrick/commit/fbe5cf2bd46a46bd2a6619defa22b462bc273f2f))
* **scanner:** an unread procedure site makes its removed rows candidates ([#4554](https://github.com/carrick-tools/carrick/issues/4554)) ([0500517](https://github.com/carrick-tools/carrick/commit/0500517acae94f853b45db26bfbe5602a17fa53e))
* **scanner:** ask a hand-back caller only where its wrapper holds the transport ([#4270](https://github.com/carrick-tools/carrick/issues/4270)) ([#4301](https://github.com/carrick-tools/carrick/issues/4301)) ([d171470](https://github.com/carrick-tools/carrick/commit/d171470d7e465c9e0ac7541fdd40db53a2484f87))
* **scanner:** drop a stop beside a row only when the code decided that row ([#4208](https://github.com/carrick-tools/carrick/issues/4208)) ([cdb3dd2](https://github.com/carrick-tools/carrick/commit/cdb3dd268981f051e8114f3b15f2c8cc289363ab))
* **scanner:** key an import's uses by its binding, not its name ([#4590](https://github.com/carrick-tools/carrick/issues/4590)) ([#4832](https://github.com/carrick-tools/carrick/issues/4832)) ([54c388d](https://github.com/carrick-tools/carrick/commit/54c388d97be20ca11c74869f4e566c5524a1a39e))
* **scanner:** one record of a function handed on as a value ([#4176](https://github.com/carrick-tools/carrick/issues/4176) T1) ([#4268](https://github.com/carrick-tools/carrick/issues/4268)) ([568bef2](https://github.com/carrick-tools/carrick/commit/568bef23279359bed2fd5227f5834176d6c05f38))
* **scanner:** place an imported handler in its declaring file ([#4244](https://github.com/carrick-tools/carrick/issues/4244) T4) ([#4257](https://github.com/carrick-tools/carrick/issues/4257)) ([21182ba](https://github.com/carrick-tools/carrick/commit/21182ba16b517077de0569f989d13737e46f1c33))
* **scanner:** save a wrapper's callers when its URL runs through an unread helper ([#4026](https://github.com/carrick-tools/carrick/issues/4026)) ([718b575](https://github.com/carrick-tools/carrick/commit/718b5757e62ac7fd4121e024103f128a3992c288))
* **scanner:** save an unanswered site question on a row's line as an unread site ([#4143](https://github.com/carrick-tools/carrick/issues/4143)) ([f412038](https://github.com/carrick-tools/carrick/commit/f412038cf71f8503e6bc03f5a43c994ca17b0ce5))
* **scanner:** server procedure sites state their method through procedure_wire_label ([#4064](https://github.com/carrick-tools/carrick/issues/4064)) ([56557bb](https://github.com/carrick-tools/carrick/commit/56557bbd93f964faf46aeaccf0cb532a63313c31))
* **scanner:** tag routes registered in test-helper files as mock ([#3973](https://github.com/carrick-tools/carrick/issues/3973)) ([f292663](https://github.com/carrick-tools/carrick/commit/f292663618d9b9ef68c938d756ad7f3fe2562161))
* **scanner:** the handed walk reads the one handed record ([#4176](https://github.com/carrick-tools/carrick/issues/4176) T2) ([#4290](https://github.com/carrick-tools/carrick/issues/4290)) ([2c69156](https://github.com/carrick-tools/carrick/commit/2c691568ce2acd521b6c91e8982bac45927550c5))
* **scanner:** the held-open fold step says why it keeps a request line ([#4374](https://github.com/carrick-tools/carrick/issues/4374)) ([#4533](https://github.com/carrick-tools/carrick/issues/4533)) ([bc39ccf](https://github.com/carrick-tools/carrick/commit/bc39ccf1a3a8485be7356022891f2e11fd4ff1bf))
* **scanner:** the model row at a maker site's labelled call goes ([#4319](https://github.com/carrick-tools/carrick/issues/4319) T2) ([#4505](https://github.com/carrick-tools/carrick/issues/4505)) ([71cd8b4](https://github.com/carrick-tools/carrick/commit/71cd8b4939ec2a69ebb810c50d6a05d582cfb8ec))
* **scanner:** x.toString() over a choice reads as the choice (C11 T3b) ([#3987](https://github.com/carrick-tools/carrick/issues/3987)) ([fbdf579](https://github.com/carrick-tools/carrick/commit/fbdf5790f4d23a8e74775ae7782338a2d66f7be0))
* **sidecar:** a call-result anchor binds only a call ([#4232](https://github.com/carrick-tools/carrick/issues/4232)) ([#4235](https://github.com/carrick-tools/carrick/issues/4235)) ([ec147e2](https://github.com/carrick-tools/carrick/commit/ec147e2ec408247fde528a178374b848c635c3c1))
* **sidecar:** a consumer call result that is a bare type parameter or a generic library class states no type ([#4513](https://github.com/carrick-tools/carrick/issues/4513) P1) ([#4791](https://github.com/carrick-tools/carrick/issues/4791)) ([a5eae5e](https://github.com/carrick-tools/carrick/commit/a5eae5eaec741f6cf2282be142de6efca185508c))
* **sidecar:** a declared handler with no success reply body decides no_success_payload (T2a) ([#4795](https://github.com/carrick-tools/carrick/issues/4795)) ([74d38b4](https://github.com/carrick-tools/carrick/commit/74d38b4a6b24606f89b0715b6b49f53e22ce96f7))
* **sidecar:** a default-exported type is anchored by its declared name ([#4359](https://github.com/carrick-tools/carrick/issues/4359)) ([#4400](https://github.com/carrick-tools/carrick/issues/4400)) ([402ef9c](https://github.com/carrick-tools/carrick/commit/402ef9c51b1226c69e5ed920daaf7d219d7cbfba))
* **sidecar:** a GraphQL leaf is compared and stored in its scalar's sent type ([#4403](https://github.com/carrick-tools/carrick/issues/4403) T-B2) ([#4459](https://github.com/carrick-tools/carrick/issues/4459)) ([ac525a9](https://github.com/carrick-tools/carrick/commit/ac525a9824e5115bed0f5b94ec4b9c058d9a1777))
* **sidecar:** a hand-back member filled from a text read states no JSON contract ([#4288](https://github.com/carrick-tools/carrick/issues/4288)) ([#4298](https://github.com/carrick-tools/carrick/issues/4298)) ([fbe1b70](https://github.com/carrick-tools/carrick/commit/fbe1b705d1f2e2e9466af7888f6a18f60e8dfec3))
* **sidecar:** a line-only route row reads the labelled sends of a handler that returns nothing ([#4103](https://github.com/carrick-tools/carrick/issues/4103)) ([b5258b9](https://github.com/carrick-tools/carrick/commit/b5258b9d36fe08c5668d618bcf684620e8e1fe49))
* **sidecar:** a located bare any/unknown says declared, not not_recorded ([#4046](https://github.com/carrick-tools/carrick/issues/4046)) ([#4072](https://github.com/carrick-tools/carrick/issues/4072)) ([45996cd](https://github.com/carrick-tools/carrick/commit/45996cd8093faa19758c703246cab9f590373589))
* **sidecar:** a located status-only call on the reply names no body ([#4300](https://github.com/carrick-tools/carrick/issues/4300)) ([#4337](https://github.com/carrick-tools/carrick/issues/4337)) ([94a4dd9](https://github.com/carrick-tools/carrick/commit/94a4dd962522bab660f838f51956f6d180605536))
* **sidecar:** a request read never takes an unrelated cast or a line's first expression ([#4709](https://github.com/carrick-tools/carrick/issues/4709)) ([#4711](https://github.com/carrick-tools/carrick/issues/4711)) ([51c4540](https://github.com/carrick-tools/carrick/commit/51c454066567e5d3ed1062918b97e9f6d7ef7efc))
* **sidecar:** a request read off the reply object answers reply_state ([#4700](https://github.com/carrick-tools/carrick/issues/4700)) ([746e390](https://github.com/carrick-tools/carrick/commit/746e3906c4d6f6e188bd937949a9319875926e70))
* **sidecar:** a returned send of a repository-declared reply reads the sent value ([#4283](https://github.com/carrick-tools/carrick/issues/4283)) ([#4299](https://github.com/carrick-tools/carrick/issues/4299)) ([63849c4](https://github.com/carrick-tools/carrick/commit/63849c46a152dc635f78ba528f7199eb9df95333))
* **sidecar:** a returned send that hands back the reply reads the sent value ([#4269](https://github.com/carrick-tools/carrick/issues/4269)) ([#4282](https://github.com/carrick-tools/carrick/issues/4282)) ([da828c1](https://github.com/carrick-tools/carrick/commit/da828c14874fdf2ebfc6d9e1e7d3134d03211b2b))
* **sidecar:** a root GraphQL scalar the server's serializer rejects is not read as compatible ([#4940](https://github.com/carrick-tools/carrick/issues/4940) B1) ([#4954](https://github.com/carrick-tools/carrick/issues/4954)) ([05bc32e](https://github.com/carrick-tools/carrick/commit/05bc32eeb692153f8a2bcd947abe580e0facb70a))
* **sidecar:** a service under a hoisted root install is not a bare checkout ([#4820](https://github.com/carrick-tools/carrick/issues/4820)) ([ff25b23](https://github.com/carrick-tools/carrick/commit/ff25b23429b5fb01191a6dcf4ad7f182867ea178))
* **sidecar:** a text or line anchor outside the row's own handler gives unknown (T2) ([#4727](https://github.com/carrick-tools/carrick/issues/4727)) ([6ebcd44](https://github.com/carrick-tools/carrick/commit/6ebcd448a9c0084d4e48d535cabc875a8444b6a8))
* **sidecar:** a wrapper's hand-back object is not the response body ([#4185](https://github.com/carrick-tools/carrick/issues/4185)) ([#4192](https://github.com/carrick-tools/carrick/issues/4192)) ([54ca9cb](https://github.com/carrick-tools/carrick/commit/54ca9cb927c7406797cdef0e4580ab0305128968))
* **sidecar:** an open wrapper generic is not replaced by the next argument ([#4689](https://github.com/carrick-tools/carrick/issues/4689)) ([#4699](https://github.com/carrick-tools/carrick/issues/4699)) ([7354f2d](https://github.com/carrick-tools/carrick/commit/7354f2d5e97df67a0cdeab2b35d0bc6174945052))
* **sidecar:** call_result reads an open type parameter through through_call ([#4375](https://github.com/carrick-tools/carrick/issues/4375)) ([#4387](https://github.com/carrick-tools/carrick/issues/4387)) ([a757caf](https://github.com/carrick-tools/carrick/commit/a757caff3ad92616916c76836a9cb90253c9624b))
* **sidecar:** compare GraphQL fields the root record lacks or converts in the type the served schema declares ([#4732](https://github.com/carrick-tools/carrick/issues/4732)) ([229e25e](https://github.com/carrick-tools/carrick/commit/229e25e455d088e2aa8350223052edfacbc85bbb))
* **sidecar:** error and redirect only returns decide no_success_payload ([#4148](https://github.com/carrick-tools/carrick/issues/4148)) ([#4149](https://github.com/carrick-tools/carrick/issues/4149)) ([3e1d2a2](https://github.com/carrick-tools/carrick/commit/3e1d2a2f79d95ea9217913551ff282c558ffdb26))
* **sidecar:** GraphQL producer responses are compared and stored in wire form ([#4275](https://github.com/carrick-tools/carrick/issues/4275) T1) ([#4399](https://github.com/carrick-tools/carrick/issues/4399)) ([e4410da](https://github.com/carrick-tools/carrick/commit/e4410da81fbbd6db5bee53d0d1030cb224530345))
* **sidecar:** npm test runs every top-level test file, same list as CI ([#4310](https://github.com/carrick-tools/carrick/issues/4310)) ([#4312](https://github.com/carrick-tools/carrick/issues/4312)) ([47f8eea](https://github.com/carrick-tools/carrick/commit/47f8eea0a215bfc0ac28268aa50de3d431f2cfe3))
* **sidecar:** one status-only shape; every registration on the ask's line ([#4341](https://github.com/carrick-tools/carrick/issues/4341), [#4309](https://github.com/carrick-tools/carrick/issues/4309)) ([#4383](https://github.com/carrick-tools/carrick/issues/4383)) ([5670672](https://github.com/carrick-tools/carrick/commit/5670672538750b4466de786b9f7d51c23bb33f78))
* **sidecar:** package tools the scan spawns get only the environment they need ([#4116](https://github.com/carrick-tools/carrick/issues/4116)) ([44c9b35](https://github.com/carrick-tools/carrick/commit/44c9b356be4100db1fd13d2e7894a0400774b461))
* **sidecar:** read a conditional JSON.stringify request body through each arm ([#4308](https://github.com/carrick-tools/carrick/issues/4308)) ([bbc8806](https://github.com/carrick-tools/carrick/commit/bbc8806c24a2bdd33451c0f919f373a36427f1ce))
* **sidecar:** stop() kills a sidecar that ignores SIGTERM ([#4781](https://github.com/carrick-tools/carrick/issues/4781)) ([#4785](https://github.com/carrick-tools/carrick/issues/4785)) ([f5e4222](https://github.com/carrick-tools/carrick/commit/f5e422204002c707c8c68d73e808a467c965bd23))
* **sidecar:** the compiler engine's matched pass sets a service up as the scan does ([#5001](https://github.com/carrick-tools/carrick/issues/5001)) ([f71bf8e](https://github.com/carrick-tools/carrick/commit/f71bf8e6e681078bc9c375f2e15f90cdb91d9d04))
* **signature:** store a signature on one line with its member separators (carrick[#4248](https://github.com/carrick-tools/carrick/issues/4248)) ([#4263](https://github.com/carrick-tools/carrick/issues/4263)) ([46ee8ca](https://github.com/carrick-tools/carrick/commit/46ee8cad2c37e095af4297f4a8ab7606b0b41cb9))
* **site_rows:** a fact replaces a same-key base-path row at its call ([#4434](https://github.com/carrick-tools/carrick/issues/4434)) ([#4465](https://github.com/carrick-tools/carrick/issues/4465)) ([84e4a13](https://github.com/carrick-tools/carrick/commit/84e4a137d5db6e1cfe429a0d5516a214e301e3f7))
* **site_rows:** a fact replaces the old-path rows of its own request ([#4436](https://github.com/carrick-tools/carrick/issues/4436)) ([b106961](https://github.com/carrick-tools/carrick/commit/b106961442b6e1083355242c2b5fdbe8cfbc1640))
* **site_rows:** a fact that restates an old-path row keeps its graph role (0.3.157 lost rows) ([#4509](https://github.com/carrick-tools/carrick/issues/4509)) ([36a32a7](https://github.com/carrick-tools/carrick/commit/36a32a791092f43da8cf32c972225ea4ee519e4a))
* **site_rows:** a row keyed as another site row at the same call is that row's ([#4470](https://github.com/carrick-tools/carrick/issues/4470)) ([a1e4ad2](https://github.com/carrick-tools/carrick/commit/a1e4ad2bf5c4df8f009046439f27f1b51fe2be13))
* **site-payloads:** a caller row takes the body slot of the site that yielded to it ([#4295](https://github.com/carrick-tools/carrick/issues/4295)) ([be332a6](https://github.com/carrick-tools/carrick/commit/be332a65bf2d894e93d18af08e625ceddc2ad839))
* **skills:** the audit skill classes similar functions by what they read, signature and a quoted difference ([#4896](https://github.com/carrick-tools/carrick/issues/4896)) ([caf0ba5](https://github.com/carrick-tools/carrick/commit/caf0ba5492b32669b74bf784e90e5029ad7c57b5))
* **skills:** the audit skill states its index, stops on an empty list and prices itself from a run ([#4887](https://github.com/carrick-tools/carrick/issues/4887)) ([8961910](https://github.com/carrick-tools/carrick/commit/8961910160054ed76aa57ab1a0941fc731c73755))
* Stop names a re-check that ran past its budget when an earlier Stop saw it running ([#5030](https://github.com/carrick-tools/carrick/issues/5030)) ([051d208](https://github.com/carrick-tools/carrick/commit/051d208224f2ec0a6594a5ddc82b1469ce3561ea))
* Stop names files that share a reason in one clause, not one sentence per file ([#5059](https://github.com/carrick-tools/carrick/issues/5059)) ([59b310a](https://github.com/carrick-tools/carrick/commit/59b310a6ea86c1a370784a21db6e1e149fbeda89))
* tell the answer from the map by a boundary on stdout ([#4357](https://github.com/carrick-tools/carrick/issues/4357)) ([#4369](https://github.com/carrick-tools/carrick/issues/4369)) ([cea2002](https://github.com/carrick-tools/carrick/commit/cea2002bb1c81576f6eea6e38e3d02c8acbd14e2))
* the CARRICK_OUTPUT_JSON output carries the unread site keys ([#4144](https://github.com/carrick-tools/carrick/issues/4144)) ([0673ade](https://github.com/carrick-tools/carrick/commit/0673ade98226088245e97dbbc6cb1f9695896e3c))
* the library reader logs and saves its sites when no compiler engine ran ([#3948](https://github.com/carrick-tools/carrick/issues/3948)) ([#4158](https://github.com/carrick-tools/carrick/issues/4158)) ([9cdbd24](https://github.com/carrick-tools/carrick/commit/9cdbd24018520307b42168e4d4f80720130dba44))
* the site fold asks is_candidate whether a row is a fact ([#4170](https://github.com/carrick-tools/carrick/issues/4170)) ([#4224](https://github.com/carrick-tools/carrick/issues/4224)) ([f4d944e](https://github.com/carrick-tools/carrick/commit/f4d944e994c37052768a8d1dd3001622f7c49138))
* **trpc:** a removed procedure a client still calls states a break row ([#4559](https://github.com/carrick-tools/carrick/issues/4559)) ([a1027f8](https://github.com/carrick-tools/carrick/commit/a1027f8e4a98dce5452b5d55e0c1dfb423c409d1))
* **trpc:** judge a procedure pair from the consumer's own code ([#937](https://github.com/carrick-tools/carrick/issues/937) T-B) ([#4591](https://github.com/carrick-tools/carrick/issues/4591)) ([5016ae6](https://github.com/carrick-tools/carrick/commit/5016ae6e50c94a8a743ea5717da0628a39e6b1d6))
* **types:** a dead result ask publishes its labelled calls unread, not as the envelope ([#4154](https://github.com/carrick-tools/carrick/issues/4154)) ([#4173](https://github.com/carrick-tools/carrick/issues/4173)) ([d059fd9](https://github.com/carrick-tools/carrick/commit/d059fd9a9ff6c7d6231e7b4c0a951219ac30906c))
* **unread sites:** save a sibling-helper route registration as an HTTP route (T3a) ([#4015](https://github.com/carrick-tools/carrick/issues/4015)) ([e8e22dc](https://github.com/carrick-tools/carrick/commit/e8e22dc5f3a63a2d7da78452adf622ad7fda670d))
* **unread-sites:** the cap lists operation rows first ([#4029](https://github.com/carrick-tools/carrick/issues/4029)) ([75707f1](https://github.com/carrick-tools/carrick/commit/75707f1ab236ef82d56ad23c6e29de7e56a28233))
* **unread:** a dead declaration ask saves the calls it would have decided unanswered ([#4160](https://github.com/carrick-tools/carrick/issues/4160)) ([f259af3](https://github.com/carrick-tools/carrick/commit/f259af33fa859b21cfcf699a21299fb934feb739))
* **unread:** a failed implementations ask marks its interface_member sites unanswered ([#3999](https://github.com/carrick-tools/carrick/issues/3999)) ([9f68494](https://github.com/carrick-tools/carrick/commit/9f6849441407e172459ef28de6f7a8ccb49d3205))
* **unread:** sites a dead scope check leaves open say unanswered ([#4155](https://github.com/carrick-tools/carrick/issues/4155)) ([#4177](https://github.com/carrick-tools/carrick/issues/4177)) ([e699fc6](https://github.com/carrick-tools/carrick/commit/e699fc62db200a9d4910aa29e2da35e9f27ec7e0))
* **upload:** every presigned S3 PUT names its Content-Length, zero included ([#4809](https://github.com/carrick-tools/carrick/issues/4809)) ([6ea2fc2](https://github.com/carrick-tools/carrick/commit/6ea2fc2faebdd05ee59d3afa147f4eff85ef1a49))
* **url-normalizer:** an expression path segment keeps its true row ([#4514](https://github.com/carrick-tools/carrick/issues/4514) T1) ([#4523](https://github.com/carrick-tools/carrick/issues/4523)) ([96a4308](https://github.com/carrick-tools/carrick/commit/96a4308c7ca0a9cd7cccd9cdfcb6a941775a1a67))
* **url:** a declared variable read as import.meta.env.X strips from a template base ([#4844](https://github.com/carrick-tools/carrick/issues/4844)) ([9867ea7](https://github.com/carrick-tools/carrick/commit/9867ea702251f9537b306e3c288853146e3d4346))
* **visitor:** name a wrapped callback on an exported object for its member ([#4957](https://github.com/carrick-tools/carrick/issues/4957)) ([df177cb](https://github.com/carrick-tools/carrick/commit/df177cbe25a96038a91b7d52be24676cf550a266))
* withdraw a model route row inside a handler another file registers ([#4238](https://github.com/carrick-tools/carrick/issues/4238)) ([#4258](https://github.com/carrick-tools/carrick/issues/4258)) ([838a099](https://github.com/carrick-tools/carrick/commit/838a0993ab55e388ad4987670576008c0cc00799))


### Refactoring

* **check-probe:** the judge's message rules are exported for the early check (no behaviour change) ([#4760](https://github.com/carrick-tools/carrick/issues/4760)) ([5e74ae2](https://github.com/carrick-tools/carrick/commit/5e74ae27312a789fa5aaa79bf5a40bee5d2567d3))
* **check:** the similar-function ranker can be written and read back ([#4034](https://github.com/carrick-tools/carrick/issues/4034) T3-2) ([#4438](https://github.com/carrick-tools/carrick/issues/4438)) ([3f883ca](https://github.com/carrick-tools/carrick/commit/3f883ca363e9afed7a5889b4ea8cdbafa61e89a3))
* **scanner:** Default for InferredType, ApiEndpointDetails, ResolvedEndpoint ([#4320](https://github.com/carrick-tools/carrick/issues/4320)) ([#4321](https://github.com/carrick-tools/carrick/issues/4321)) ([a704c8f](https://github.com/carrick-tools/carrick/commit/a704c8f1c5a795000c4cd6ea025a4f918173981b))
* **scanner:** delete the new_url_target rule (C11) ([#3951](https://github.com/carrick-tools/carrick/issues/3951)) ([81038ec](https://github.com/carrick-tools/carrick/commit/81038ec9f35d3379d6e792511bb095fe911476f3))
* **sidecar:** one node locator and one machinery test for the compiler engine's infer and capture ([#3500](https://github.com/carrick-tools/carrick/issues/3500)) ([#3813](https://github.com/carrick-tools/carrick/issues/3813)) ([757189f](https://github.com/carrick-tools/carrick/commit/757189f9df4c033285946d15a84e775394d246d8))
* **sidecar:** one raw-TypeScript reader of a reply's HTTP status (T1) ([#4790](https://github.com/carrick-tools/carrick/issues/4790)) ([8f88238](https://github.com/carrick-tools/carrick/commit/8f88238b1979718c23262082ca7409faf115a637))
* **socket:** delete the socket.io package-name rules from the socket pass (C06 D3) ([#3854](https://github.com/carrick-tools/carrick/issues/3854)) ([25d37bc](https://github.com/carrick-tools/carrick/commit/25d37bcfd54bfd688cdc4913344984df8fe0d592))


### Performance

* **engine:** send the library-store ask before the implementations ask, and start each service's compiler engine before its discovery ([#3869](https://github.com/carrick-tools/carrick/issues/3869)) ([3b7b508](https://github.com/carrick-tools/carrick/commit/3b7b508bb6c25ea080a765e5c3f26ebb1bf4b52c))
* **held:** no twin pass after a request that changed no text ([#4567](https://github.com/carrick-tools/carrick/issues/4567)) ([604e236](https://github.com/carrick-tools/carrick/commit/604e2366ebf8f361924483201f872e44b2310367))
* **held:** the twin pass asks the compiler for all armed files at once ([#4568](https://github.com/carrick-tools/carrick/issues/4568)) ([1180f44](https://github.com/carrick-tools/carrick/commit/1180f44ee306111e51f32cb5c229a0c94e951038))
* **hook:** a session write prunes the sessions folder at most once an hour ([#4038](https://github.com/carrick-tools/carrick/issues/4038)) ([2d4a1b8](https://github.com/carrick-tools/carrick/commit/2d4a1b8b909f53efd5adcf78c782874e3dc8cb25))
* **hook:** late delivery reads only what may still be owed ([#4037](https://github.com/carrick-tools/carrick/issues/4037)) ([2bf80a8](https://github.com/carrick-tools/carrick/commit/2bf80a8403e3f623aabf8679024a075635ef4b89))
* **hook:** run the post-edit probe beside the fact lines ([#4594](https://github.com/carrick-tools/carrick/issues/4594)) ([1ca6194](https://github.com/carrick-tools/carrick/commit/1ca61948b3ab9a43bc0f0dac74eb5a140daa8e68))
* **local-mode:** one --each probe reads once ([#4389](https://github.com/carrick-tools/carrick/issues/4389)) ([#4507](https://github.com/carrick-tools/carrick/issues/4507)) ([3606814](https://github.com/carrick-tools/carrick/commit/3606814ceef21eeb3ceb3a013974d2f60ae5d643))
* **local-mode:** the probe reads a kept file, not every blob ([#4034](https://github.com/carrick-tools/carrick/issues/4034) T3-3) ([#4469](https://github.com/carrick-tools/carrick/issues/4469)) ([ecf8c8a](https://github.com/carrick-tools/carrick/commit/ecf8c8acc5451fa1e0edf47e5df3d26f15dc62a0))
* **local-mode:** the probe times each step and copies no blob ([#4426](https://github.com/carrick-tools/carrick/issues/4426)) ([aba4e35](https://github.com/carrick-tools/carrick/commit/aba4e35700ec6d57b4593fd10555068c2a79e19f)), closes [#4034](https://github.com/carrick-tools/carrick/issues/4034)
* **match:** split each path once in the pairing pool ([#3875](https://github.com/carrick-tools/carrick/issues/3875)) ([2ed4a8c](https://github.com/carrick-tools/carrick/commit/2ed4a8c6d705a65c51fe7a08f98c088975056c52))


### Documentation

* **check:** --no-rescan wording matches the probe that never walks ([#4405](https://github.com/carrick-tools/carrick/issues/4405)) ([7f4c844](https://github.com/carrick-tools/carrick/commit/7f4c8445d88618de0c6c9ab2fc95e39431db2312))
* **check:** .carrick/probe/, the kept reads --no-rescan answers from ([#4034](https://github.com/carrick-tools/carrick/issues/4034) T3-docs) ([#4506](https://github.com/carrick-tools/carrick/issues/4506)) ([26e522c](https://github.com/carrick-tools/carrick/commit/26e522c16d25e8de4011624b86630186c8f4454b))
* client semantics names command-object sends ([#3473](https://github.com/carrick-tools/carrick/issues/3473)) ([dcd7bd1](https://github.com/carrick-tools/carrick/commit/dcd7bd13741e05daab93ed2dc177f77ec884c33c))
* **hook:** name the plan in stop-wait's reference by what it covers ([#3964](https://github.com/carrick-tools/carrick/issues/3964)) ([00c0779](https://github.com/carrick-tools/carrick/commit/00c07797faf00e6669b788065bd49268a772a567))
* **init:** what init hides from git, what it leaves to the team, and how new skills arrive ([#4905](https://github.com/carrick-tools/carrick/issues/4905)) ([ef54ee4](https://github.com/carrick-tools/carrick/commit/ef54ee44b34aa101fb1bf8b47daeb2003d302c3a))
* local-mode output lists the hosted sync record ([#3469](https://github.com/carrick-tools/carrick/issues/3469)) ([14bbbc5](https://github.com/carrick-tools/carrick/commit/14bbbc50f3b8586092397c4b8bc289cf2a317c5a))
* **local-mode:** a shared file's re-check reads its readers ([#4412](https://github.com/carrick-tools/carrick/issues/4412)) ([#4475](https://github.com/carrick-tools/carrick/issues/4475)) ([4bd8145](https://github.com/carrick-tools/carrick/commit/4bd8145168357600b8e850e071cd038cc16920ee))
* no hook waits for a running re-check ([#3926](https://github.com/carrick-tools/carrick/issues/3926)) ([2e8b8de](https://github.com/carrick-tools/carrick/commit/2e8b8debf6669848ab93e1f58b32cc48eda526e0))
* **runner:** type loss holds the stored index; memory deaths re-analysed at the run's cap ([#4147](https://github.com/carrick-tools/carrick/issues/4147), [#4182](https://github.com/carrick-tools/carrick/issues/4182)) ([#4222](https://github.com/carrick-tools/carrick/issues/4222)) ([fcf991c](https://github.com/carrick-tools/carrick/commit/fcf991c3bfe9e95db124deb1fc2a2f35b0ec1e8a))
* **sidecar:** the declared reason is stated by the code or a library it uses (carrick[#3995](https://github.com/carrick-tools/carrick/issues/3995) T7) ([#4243](https://github.com/carrick-tools/carrick/issues/4243)) ([d0c32c9](https://github.com/carrick-tools/carrick/commit/d0c32c98c9c274590ccc36dadc4840d1a1eea0c4))
* **task-skills:** which agent's files init writes, the temp-file exclude line, and a team's committed files ([#4992](https://github.com/carrick-tools/carrick/issues/4992)) ([7367114](https://github.com/carrick-tools/carrick/commit/73671141a5b751030ba2de168b4e6765ff27a35d))
* the Carrick section in AGENTS.md is one line, and the rules are in .carrick/RULES.md ([#5066](https://github.com/carrick-tools/carrick/issues/5066)) ([b90c155](https://github.com/carrick-tools/carrick/commit/b90c155c7dc60aff02f54ee9540bf65e9024f7bc))
* the edit hook lists the functions a new function may already exist as ([#4386](https://github.com/carrick-tools/carrick/issues/4386)) ([6bb76cc](https://github.com/carrick-tools/carrick/commit/6bb76cc05ae9e0fb3325f7792403bdd0be5cbca6))
* the generated operations marker and older-scanner behaviour (C16 T2) ([#3812](https://github.com/carrick-tools/carrick/issues/3812)) ([285fa6c](https://github.com/carrick-tools/carrick/commit/285fa6cc6077da43e92cafd07ab9e32422cb666b))
* the local boundary note and status no longer carry a route-literal count ([#3761](https://github.com/carrick-tools/carrick/issues/3761)) ([a15238d](https://github.com/carrick-tools/carrick/commit/a15238debffaa1ee44695357cfe805f577da3f70))
* the recheck block's engine_ready field ([#3948](https://github.com/carrick-tools/carrick/issues/3948)) ([#4179](https://github.com/carrick-tools/carrick/issues/4179)) ([ac6e4b6](https://github.com/carrick-tools/carrick/commit/ac6e4b6ea08521bf087dcd901117c2565d1b6265))
* **update-check:** hook entries call the launcher, not a bare carrick ([#4763](https://github.com/carrick-tools/carrick/issues/4763)) ([c821e03](https://github.com/carrick-tools/carrick/commit/c821e0351c439280409576aa2ddf6fa97aac4118))
* what the hooks deliver, with no reuse nudge ([#3464](https://github.com/carrick-tools/carrick/issues/3464)) ([4281298](https://github.com/carrick-tools/carrick/commit/4281298a3965d540c3dc4ad8a691dd5fc8391ae7))


### CI/CD

* **plugin:** install the packed package on Node 26, the newest current line ([#4761](https://github.com/carrick-tools/carrick/issues/4761)) ([2e736e8](https://github.com/carrick-tools/carrick/commit/2e736e8d5dccd82767b549739989b4e9a4d02fc5))
* **plugin:** run the package suite in the merge queue ([#4140](https://github.com/carrick-tools/carrick/issues/4140)) ([60b9719](https://github.com/carrick-tools/carrick/commit/60b9719709962cc064064ed4aea03d6f1001c6ba))
* rebalance Rust test shards and install nextest from a pinned binary ([#4566](https://github.com/carrick-tools/carrick/issues/4566)) ([2c6230d](https://github.com/carrick-tools/carrick/commit/2c6230dc0d87c4d66d972f3e60de0e1f9a0bacc1))
* **release:** cut from the release pointer branch; release-please only writes the version PR ([#4043](https://github.com/carrick-tools/carrick/issues/4043)) ([54f9c98](https://github.com/carrick-tools/carrick/commit/54f9c98a3ca7839a33fc2b4bd0de5a2bf4413c85))
* **release:** release-cut-check.py, the one gate every cut reads ([#4042](https://github.com/carrick-tools/carrick/issues/4042)) ([338df4c](https://github.com/carrick-tools/carrick/commit/338df4c52cba90510702d06bcc9d9b8413495c1f))
* resolve "latest" to the newest release that carries the Linux asset ([#4454](https://github.com/carrick-tools/carrick/issues/4454)) ([563e9bd](https://github.com/carrick-tools/carrick/commit/563e9bd7c0084f3c597bed90e228b69d0bd93e97)), closes [#4451](https://github.com/carrick-tools/carrick/issues/4451)
* shed the slowest Rust test shards onto the lightest ([#4580](https://github.com/carrick-tools/carrick/issues/4580)) ([0e447de](https://github.com/carrick-tools/carrick/commit/0e447dec489aac1375f4d70c3c41f4123d9b2474))
* **sidecar:** the shard runner kills and names a hung test file ([#4752](https://github.com/carrick-tools/carrick/issues/4752)) ([#4757](https://github.com/carrick-tools/carrick/issues/4757)) ([da23e6a](https://github.com/carrick-tools/carrick/commit/da23e6a580cdf583f3500193630f70cd4b63c9c6))

## [0.3.179](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.178...carrick-v0.3.179) (2026-11-23)


### Features

* **npm:** send daily hook usage counts after a one-time notice ([#5084](https://github.com/carrick-tools/carrick/issues/5084)) ([63fea6f](https://github.com/carrick-tools/carrick/commit/63fea6f79f0a4b924d2e949da3bce3dcfccae003))

## [0.3.178](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.177...carrick-v0.3.178) (2026-11-23)


### Bug Fixes

* **init:** rule 5 tells the agent each edit is checked in the background ([#5079](https://github.com/carrick-tools/carrick/issues/5079)) ([9722dab](https://github.com/carrick-tools/carrick/commit/9722dab6e0233ecc0cb431f7665cd2d6681684a6)), closes [#5076](https://github.com/carrick-tools/carrick/issues/5076)

## [0.3.177](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.176...carrick-v0.3.177) (2026-11-23)


### Bug Fixes

* **intents:** reuse a previous sentence only for the same function ([#5067](https://github.com/carrick-tools/carrick/issues/5067)) ([9ba3048](https://github.com/carrick-tools/carrick/commit/9ba30484ddb6fadeee0432cc328c498940e41611))


### Documentation

* the Carrick section in AGENTS.md is one line, and the rules are in .carrick/RULES.md ([#5066](https://github.com/carrick-tools/carrick/issues/5066)) ([b90c155](https://github.com/carrick-tools/carrick/commit/b90c155c7dc60aff02f54ee9540bf65e9024f7bc))

## [0.3.176](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.175...carrick-v0.3.176) (2026-11-22)


### Features

* **init:** one line in AGENTS.md and CLAUDE.md, the rules in .carrick/RULES.md ([#5064](https://github.com/carrick-tools/carrick/issues/5064)) ([7200b40](https://github.com/carrick-tools/carrick/commit/7200b4016f913e63b0adbd79f79d52507e5ff948))
* **matched-pass:** type each end of a carrick.matched/2 record (T-S1) ([#5057](https://github.com/carrick-tools/carrick/issues/5057)) ([54027a6](https://github.com/carrick-tools/carrick/commit/54027a6b2d0212a057c1eb678f262bd728525c1d))


### Bug Fixes

* a .carrick folder with no index is not a workspace, and the Deno read writes nothing into a service folder ([#5028](https://github.com/carrick-tools/carrick/issues/5028)) ([ef06eb8](https://github.com/carrick-tools/carrick/commit/ef06eb89bfb64e62113da666662a3102d16a1c9b))
* a re-check names a stale service only when it pairs with or reads the edited file ([#5061](https://github.com/carrick-tools/carrick/issues/5061)) ([775f80b](https://github.com/carrick-tools/carrick/commit/775f80bc8475be05f6056da9b51f20dbfa5f8964))

## [0.3.175](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.174...carrick-v0.3.175) (2026-11-22)


### Features

* **npm:** chain line (Edit and Read) names every other-service caller with its expected type ([#5044](https://github.com/carrick-tools/carrick/issues/5044)) ([a03c20c](https://github.com/carrick-tools/carrick/commit/a03c20c1e58aff8e2d0af69c7efb3ea6fe0f9484))


### Bug Fixes

* "called from N other files" counts calls written at the top of a file or in a callback ([#5050](https://github.com/carrick-tools/carrick/issues/5050)) ([988391b](https://github.com/carrick-tools/carrick/commit/988391b7843ffdeccbc36a316e9b8cbcb3c2c6eb)), closes [#5041](https://github.com/carrick-tools/carrick/issues/5041)
* a file in a git worktree is never judged by the main checkout's compiler engine, and the session is told once ([#5040](https://github.com/carrick-tools/carrick/issues/5040)) ([b28495b](https://github.com/carrick-tools/carrick/commit/b28495b40035d280e15299b2d014443926b8d537))
* a re-check started in a git worktree records its budget miss under that worktree, not the main checkout ([#5049](https://github.com/carrick-tools/carrick/issues/5049)) ([1401c88](https://github.com/carrick-tools/carrick/commit/1401c88a04c410402982d1b06de734b88e9389e0))
* carrick init downloads the fact file, and a file read before it lands gets its fact lines at the next hook ([#5058](https://github.com/carrick-tools/carrick/issues/5058)) ([a9c1300](https://github.com/carrick-tools/carrick/commit/a9c1300610066efffba45cee00895f123d618882))
* Stop names files that share a reason in one clause, not one sentence per file ([#5059](https://github.com/carrick-tools/carrick/issues/5059)) ([59b310a](https://github.com/carrick-tools/carrick/commit/59b310a6ea86c1a370784a21db6e1e149fbeda89))

## [0.3.174](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.173...carrick-v0.3.174) (2026-11-22)


### Bug Fixes

* a checkout whose folder name differs from the repo's gets its compiler engine and fact lines (origin match) ([#5027](https://github.com/carrick-tools/carrick/issues/5027)) ([f1ed11d](https://github.com/carrick-tools/carrick/commit/f1ed11de3be2872bbf9bf0d4690a0ab945149293))
* an edit made while the compiler engine starts is checked once it is ready ([#5031](https://github.com/carrick-tools/carrick/issues/5031)) ([a503a1d](https://github.com/carrick-tools/carrick/commit/a503a1d498520fe8f61380fd6a778cb0c61acbdd))
* boundary unread and model lines say what the count is ([#5025](https://github.com/carrick-tools/carrick/issues/5025)) ([01bfb9c](https://github.com/carrick-tools/carrick/commit/01bfb9cd1b71aec86d6f5f73040af3b45f94baa6))
* Stop names a re-check that ran past its budget when an earlier Stop saw it running ([#5030](https://github.com/carrick-tools/carrick/issues/5030)) ([051d208](https://github.com/carrick-tools/carrick/commit/051d208224f2ec0a6594a5ddc82b1469ce3561ea))

## [0.3.173](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.172...carrick-v0.3.173) (2026-11-21)


### Bug Fixes

* **held:** start the engine on the next turn so the cold answer returns first ([#5014](https://github.com/carrick-tools/carrick/issues/5014)) ([#5015](https://github.com/carrick-tools/carrick/issues/5015)) ([113e57b](https://github.com/carrick-tools/carrick/commit/113e57b8ac7bec7356e0b3a714c0dc87c657d549))

## [0.3.172](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.171...carrick-v0.3.172) (2026-11-20)


### Features

* **matched:** the type stage and judge read a GraphQL field pair (SB4-1a) ([#5007](https://github.com/carrick-tools/carrick/issues/5007)) ([1589689](https://github.com/carrick-tools/carrick/commit/15896898c758443875d4b543da55324b8bddea04))


### Bug Fixes

* **npm:** a service with no rows asks for no engine admission and leaves no note ([#5008](https://github.com/carrick-tools/carrick/issues/5008)) ([#5009](https://github.com/carrick-tools/carrick/issues/5009)) ([1575896](https://github.com/carrick-tools/carrick/commit/1575896a5f403d760d3b2e4cd96d4fe91a96dbd6))
* **npm:** never end a busy daemon of this build for a late hello ([#4991](https://github.com/carrick-tools/carrick/issues/4991)) ([#5006](https://github.com/carrick-tools/carrick/issues/5006)) ([a651f4e](https://github.com/carrick-tools/carrick/commit/a651f4eb2d0fcc9ba4b2ef4abb1e722773281b87))

## [0.3.171](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.170...carrick-v0.3.171) (2026-11-20)


### Features

* **check:** print possible pairs a model found for the changed files ([#4982](https://github.com/carrick-tools/carrick/issues/4982)) ([48181fb](https://github.com/carrick-tools/carrick/commit/48181fb7e04c5ffbab1caea0f83e191595b348b6))
* **init:** set up only the coding agent this developer uses, and say what init writes, hides and allows ([#4984](https://github.com/carrick-tools/carrick/issues/4984)) ([e3da910](https://github.com/carrick-tools/carrick/commit/e3da91037efbaf96c249fe55ca8e8941c00b880d))
* **npm:** edit-time fact lines show possible pairs a model found ([#4990](https://github.com/carrick-tools/carrick/issues/4990)) ([c496f79](https://github.com/carrick-tools/carrick/commit/c496f7968c2dd539c92c0b31947e897bc82e25de))
* **scanner:** keep position rows for the cloud runner when it asks (L8) ([#5004](https://github.com/carrick-tools/carrick/issues/5004)) ([ec5c9e5](https://github.com/carrick-tools/carrick/commit/ec5c9e5eebfd6dfeb51a3f9059f39b50314ab067))
* **scanner:** the engine pass over a model's pairs (__matched-pass) ([#4986](https://github.com/carrick-tools/carrick/issues/4986)) ([d46b627](https://github.com/carrick-tools/carrick/commit/d46b627557a4abd5a82c51c9d75045c85b7318a4))


### Bug Fixes

* **init:** a change in the index's counts alone never rewrites the rules section ([#4999](https://github.com/carrick-tools/carrick/issues/4999)) ([344d211](https://github.com/carrick-tools/carrick/commit/344d211a5a45cd078b9021aa600aab1f19831e66))
* **init:** the exclude block keeps a running check's temporary files out of git status ([#4983](https://github.com/carrick-tools/carrick/issues/4983)) ([f85acde](https://github.com/carrick-tools/carrick/commit/f85acde9f3d0e7354cfa9b7aacb809fb8e44a9b5))
* **sidecar:** the compiler engine's matched pass sets a service up as the scan does ([#5001](https://github.com/carrick-tools/carrick/issues/5001)) ([f71bf8e](https://github.com/carrick-tools/carrick/commit/f71bf8e6e681078bc9c375f2e15f90cdb91d9d04))


### Documentation

* **task-skills:** which agent's files init writes, the temp-file exclude line, and a team's committed files ([#4992](https://github.com/carrick-tools/carrick/issues/4992)) ([7367114](https://github.com/carrick-tools/carrick/commit/73671141a5b751030ba2de168b4e6765ff27a35d))

## [0.3.170](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.169...carrick-v0.3.170) (2026-11-20)


### Bug Fixes

* **derive:** a workspace nested below the repo root adds its members as services ([#4967](https://github.com/carrick-tools/carrick/issues/4967)) ([2defa96](https://github.com/carrick-tools/carrick/commit/2defa9673bfd2f51806a0965d08f49f86cec1572))

## [0.3.169](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.168...carrick-v0.3.169) (2026-11-20)


### Bug Fixes

* **visitor:** name a wrapped callback on an exported object for its member ([#4957](https://github.com/carrick-tools/carrick/issues/4957)) ([df177cb](https://github.com/carrick-tools/carrick/commit/df177cbe25a96038a91b7d52be24676cf550a266))

## [0.3.168](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.167...carrick-v0.3.168) (2026-11-20)


### Bug Fixes

* **held:** count a GraphQL row kept silent only by the declared fill as not checked ([#4940](https://github.com/carrick-tools/carrick/issues/4940) S1, S2) ([#4955](https://github.com/carrick-tools/carrick/issues/4955)) ([372b156](https://github.com/carrick-tools/carrick/commit/372b156fc4d438ff14e22c2945fe0f6d3ca323df))
* **sidecar:** a root GraphQL scalar the server's serializer rejects is not read as compatible ([#4940](https://github.com/carrick-tools/carrick/issues/4940) B1) ([#4954](https://github.com/carrick-tools/carrick/issues/4954)) ([05bc32e](https://github.com/carrick-tools/carrick/commit/05bc32eeb692153f8a2bcd947abe580e0facb70a))

## [0.3.167](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.166...carrick-v0.3.167) (2026-11-20)


### Bug Fixes

* **discovery:** ask the verifier about a labelled member a re-exported class lands in ([#4882](https://github.com/carrick-tools/carrick/issues/4882)) ([66c768d](https://github.com/carrick-tools/carrick/commit/66c768da3aa8ebcb101f1b0a91932f4f801003b6))
* **held:** an ask that finds no daemon starts one and says the check is starting ([#4939](https://github.com/carrick-tools/carrick/issues/4939)) ([#4942](https://github.com/carrick-tools/carrick/issues/4942)) ([d2db6c4](https://github.com/carrick-tools/carrick/commit/d2db6c47d79a68118734d21c5c3cd83c36ef971c))

## [0.3.166](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.165...carrick-v0.3.166) (2026-11-20)


### Features

* **held:** show what the compiler check does not check ([#4897](https://github.com/carrick-tools/carrick/issues/4897)) ([ccc346f](https://github.com/carrick-tools/carrick/commit/ccc346f88bb6a21af2e34a04f834750f45ae2243))
* **held:** the compiler check is on by default ([#4910](https://github.com/carrick-tools/carrick/issues/4910)) ([49fde03](https://github.com/carrick-tools/carrick/commit/49fde0343c1a602da53371ed831363b9003f3b5b))
* **init:** a task skill new in a release reaches an existing install ([#4893](https://github.com/carrick-tools/carrick/issues/4893)) ([4e187ed](https://github.com/carrick-tools/carrick/commit/4e187edb487b372f0dad7e22197ad523bb044223))
* **init:** allow Carrick's MCP tools in the settings file that holds its hooks ([#4899](https://github.com/carrick-tools/carrick/issues/4899)) ([b9a5521](https://github.com/carrick-tools/carrick/commit/b9a5521db9f51b72d6c9e956e93fb30fe48f74ff))
* **init:** connect Codex to Carrick's MCP server with its own command ([#4901](https://github.com/carrick-tools/carrick/issues/4901)) ([cab49c8](https://github.com/carrick-tools/carrick/commit/cab49c8c9e96b6e24ce672e16e44fb97999b7bbc))
* **init:** keep init's own files out of git in a single repo ([#4888](https://github.com/carrick-tools/carrick/issues/4888)) ([b78881e](https://github.com/carrick-tools/carrick/commit/b78881e43b5864c3453e9f313d668d42cc240716))


### Bug Fixes

* **held:** a caller type declared in a file the producer compiles is unarmed shared_home ([#4658](https://github.com/carrick-tools/carrick/issues/4658)) ([#4902](https://github.com/carrick-tools/carrick/issues/4902)) ([36ecfb4](https://github.com/carrick-tools/carrick/commit/36ecfb4bb99590f047d40f882b339111fdf5df50))
* **held:** a compiler break is said once, as the edit's that caused it ([#4728](https://github.com/carrick-tools/carrick/issues/4728)) ([#4895](https://github.com/carrick-tools/carrick/issues/4895)) ([a884b84](https://github.com/carrick-tools/carrick/commit/a884b846bbdbdd6dc6ff70ba491a910c1b109cef)), closes [#4742](https://github.com/carrick-tools/carrick/issues/4742)
* **held:** a service with no compiler gives back its memory slot ([#4889](https://github.com/carrick-tools/carrick/issues/4889)) ([717664c](https://github.com/carrick-tools/carrick/commit/717664c8cb056a1b38f0b1ea45feeb3d070b3c0d))
* **held:** an early compiler line says which copy of the other side it read ([#4906](https://github.com/carrick-tools/carrick/issues/4906)) ([b2d2f82](https://github.com/carrick-tools/carrick/commit/b2d2f820a3d9597f510a2602432dee84c45c2fc6))
* **held:** compiler memory rule (D8): budget a quarter of RAM, close above 1.5x settled size ([#4903](https://github.com/carrick-tools/carrick/issues/4903)) ([81ce7ce](https://github.com/carrick-tools/carrick/commit/81ce7ce23ad8307cf34aa606ba6bd446810cb87b))
* **held:** use a held pull only when it answers the text just sent ([#4890](https://github.com/carrick-tools/carrick/issues/4890)) ([8c3b04e](https://github.com/carrick-tools/carrick/commit/8c3b04e2ffb96c06142374bfe65b836ca5599b5a)), closes [#4884](https://github.com/carrick-tools/carrick/issues/4884)
* **hook:** Stop counts a stated early break once and never contradicts it ([#4904](https://github.com/carrick-tools/carrick/issues/4904)) ([d072186](https://github.com/carrick-tools/carrick/commit/d072186a549b88de9e34c699c72b7850c7024d4d))
* **local:** a re-scan with no compiler engine says the check did not run ([#4875](https://github.com/carrick-tools/carrick/issues/4875)) ([9de530b](https://github.com/carrick-tools/carrick/commit/9de530ba1cee9f474b4fbfb93d324cb677a42678))
* **skills:** the audit skill classes similar functions by what they read, signature and a quoted difference ([#4896](https://github.com/carrick-tools/carrick/issues/4896)) ([caf0ba5](https://github.com/carrick-tools/carrick/commit/caf0ba5492b32669b74bf784e90e5029ad7c57b5))
* **skills:** the audit skill states its index, stops on an empty list and prices itself from a run ([#4887](https://github.com/carrick-tools/carrick/issues/4887)) ([8961910](https://github.com/carrick-tools/carrick/commit/8961910160054ed76aa57ab1a0941fc731c73755))


### Documentation

* **init:** what init hides from git, what it leaves to the team, and how new skills arrive ([#4905](https://github.com/carrick-tools/carrick/issues/4905)) ([ef54ee4](https://github.com/carrick-tools/carrick/commit/ef54ee44b34aa101fb1bf8b47daeb2003d302c3a))

## [0.3.165](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.164...carrick-v0.3.165) (2026-11-19)


### Features

* **scan:** a client made on an env base the repo serves makes that base internal ([#4846](https://github.com/carrick-tools/carrick/issues/4846)) ([8ad1135](https://github.com/carrick-tools/carrick/commit/8ad113523d938afb6661f7e167a6f3742f9f6d5f))
* **scanner:** save a call made through a listed client into a never-asked package as package_unmatched ([#4839](https://github.com/carrick-tools/carrick/issues/4839)) ([ab0cfc6](https://github.com/carrick-tools/carrick/commit/ab0cfc6e7e8a1f8edc3a9c2ea4b846266badbd27))


### Bug Fixes

* **local-mode:** a re-check marks a verdict against a changed service in another repository ([#4837](https://github.com/carrick-tools/carrick/issues/4837)) ([731d4e5](https://github.com/carrick-tools/carrick/commit/731d4e5973ec258b5cbb58fbd53a6080f4add3a7)), closes [#4819](https://github.com/carrick-tools/carrick/issues/4819)
* **local-mode:** withhold line numbers about files that differ from the index ([#4842](https://github.com/carrick-tools/carrick/issues/4842)) ([f148401](https://github.com/carrick-tools/carrick/commit/f14840139378339fb34343998ea9962a9eaa9e27))
* **local:** a rescan at the held commit replaces the local copy ([#4853](https://github.com/carrick-tools/carrick/issues/4853)) ([37e49e2](https://github.com/carrick-tools/carrick/commit/37e49e2eddbb34aafabf49ee92b564278931cf80))
* **local:** each repo's hosted copy moves on its own ([#4838](https://github.com/carrick-tools/carrick/issues/4838)) ([f1d2e72](https://github.com/carrick-tools/carrick/commit/f1d2e72d1523e2ebd079abe50cde0969edb162f5))
* **local:** say it when a repo's local copy is kept back, in one sentence (T2) ([#4845](https://github.com/carrick-tools/carrick/issues/4845)) ([957ca7e](https://github.com/carrick-tools/carrick/commit/957ca7eae585dacd3ecef35e8a3c49090df77bd4))
* **scanner:** key an import's uses by its binding, not its name ([#4590](https://github.com/carrick-tools/carrick/issues/4590)) ([#4832](https://github.com/carrick-tools/carrick/issues/4832)) ([54c388d](https://github.com/carrick-tools/carrick/commit/54c388d97be20ca11c74869f4e566c5524a1a39e))
* **url:** a declared variable read as import.meta.env.X strips from a template base ([#4844](https://github.com/carrick-tools/carrick/issues/4844)) ([9867ea7](https://github.com/carrick-tools/carrick/commit/9867ea702251f9537b306e3c288853146e3d4346))

## [0.3.164](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.163...carrick-v0.3.164) (2026-11-18)


### Features

* **scanner:** state functions served one per folder as fact rows (named-function P1) ([#4829](https://github.com/carrick-tools/carrick/issues/4829)) ([cf6c332](https://github.com/carrick-tools/carrick/commit/cf6c33273c3cce103ff3f77acb6df3f34142c8c6))


### Bug Fixes

* **library:** save a decorated method no claim reads as no_op_claim ([#4821](https://github.com/carrick-tools/carrick/issues/4821)) ([c5cb722](https://github.com/carrick-tools/carrick/commit/c5cb722c3a137c80084133ffd3d48ccdda021dc3))
* **sidecar:** a service under a hoisted root install is not a bare checkout ([#4820](https://github.com/carrick-tools/carrick/issues/4820)) ([ff25b23](https://github.com/carrick-tools/carrick/commit/ff25b23429b5fb01191a6dcf4ad7f182867ea178))

## [0.3.163](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.162...carrick-v0.3.163) (2026-11-18)


### Features

* **held:** the early answer states a socket emit break and the re-check confirms it ([#4777](https://github.com/carrick-tools/carrick/issues/4777)) ([24d9e0d](https://github.com/carrick-tools/carrick/commit/24d9e0daaff25f0327177126b7cc7ff97ca2d600))


### Bug Fixes

* **check:** a library mark on a carried service no longer refuses the re-check ([#4811](https://github.com/carrick-tools/carrick/issues/4811)) ([04935be](https://github.com/carrick-tools/carrick/commit/04935becb556bdb96643f22f02808cefd39a0a13))
* **discovery:** bound one top-level builder read at 50,000 steps ([#3766](https://github.com/carrick-tools/carrick/issues/3766)) ([#4813](https://github.com/carrick-tools/carrick/issues/4813)) ([a0008ef](https://github.com/carrick-tools/carrick/commit/a0008efb69bd89beeba49b53f334a169525894ff))
* **engine:** a death at the capture keeps a typed stored index too ([#4145](https://github.com/carrick-tools/carrick/issues/4145)) ([#4817](https://github.com/carrick-tools/carrick/issues/4817)) ([2993c0d](https://github.com/carrick-tools/carrick/commit/2993c0dc4aaeac45607d19d77ad26d12222dfcbe))
* **engine:** the analysis's own library store ask runs on a task of its own ([#4810](https://github.com/carrick-tools/carrick/issues/4810)) ([#4815](https://github.com/carrick-tools/carrick/issues/4815)) ([118b752](https://github.com/carrick-tools/carrick/commit/118b752b16bc77fbd7beb5516fe035136383fbd4))
* **graphql:** an enum read as a type that cannot hold a string is a break ([#4747](https://github.com/carrick-tools/carrick/issues/4747)) ([#4784](https://github.com/carrick-tools/carrick/issues/4784)) ([2e1f17b](https://github.com/carrick-tools/carrick/commit/2e1f17bf4868f87900f6cb8fe768c99dfbf31ef0))
* **manifest:** every socket emit site gets its own type entry and verdict ([#4780](https://github.com/carrick-tools/carrick/issues/4780)) ([1250d11](https://github.com/carrick-tools/carrick/commit/1250d11de3390a933967928637b4b8957999e535)), closes [#4779](https://github.com/carrick-tools/carrick/issues/4779)
* **pr:** a removed HTTP route or procedure served by an unread registration the PR wrote is a candidate break row ([#3225](https://github.com/carrick-tools/carrick/issues/3225)) ([#4801](https://github.com/carrick-tools/carrick/issues/4801)) ([8bc98c9](https://github.com/carrick-tools/carrick/commit/8bc98c93f1a8c2b13773b0c1ad017b47a9a33fca))
* **recheck:** verdict against a changed, un-reread service says so ([#4773](https://github.com/carrick-tools/carrick/issues/4773)) ([#4818](https://github.com/carrick-tools/carrick/issues/4818)) ([7e43b6d](https://github.com/carrick-tools/carrick/commit/7e43b6d68c7ace9b6c5b7024bf9a4540c151bf6b))
* **scan:** name the file a slow discovery step is on, at info ([#3766](https://github.com/carrick-tools/carrick/issues/3766)) ([#4812](https://github.com/carrick-tools/carrick/issues/4812)) ([7cc23bc](https://github.com/carrick-tools/carrick/commit/7cc23bc8e361282d3585d8c1b0166c675c9491fc))
* **sidecar:** a consumer call result that is a bare type parameter or a generic library class states no type ([#4513](https://github.com/carrick-tools/carrick/issues/4513) P1) ([#4791](https://github.com/carrick-tools/carrick/issues/4791)) ([a5eae5e](https://github.com/carrick-tools/carrick/commit/a5eae5eaec741f6cf2282be142de6efca185508c))
* **sidecar:** a declared handler with no success reply body decides no_success_payload (T2a) ([#4795](https://github.com/carrick-tools/carrick/issues/4795)) ([74d38b4](https://github.com/carrick-tools/carrick/commit/74d38b4a6b24606f89b0715b6b49f53e22ce96f7))
* **upload:** every presigned S3 PUT names its Content-Length, zero included ([#4809](https://github.com/carrick-tools/carrick/issues/4809)) ([6ea2fc2](https://github.com/carrick-tools/carrick/commit/6ea2fc2faebdd05ee59d3afa147f4eff85ef1a49))

## [0.3.162](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.161...carrick-v0.3.162) (2026-11-18)


### Features

* **held:** an early break's sentence is true for the edited side ([#4767](https://github.com/carrick-tools/carrick/issues/4767)) ([a5c9d40](https://github.com/carrick-tools/carrick/commit/a5c9d4040359e527d36eab5a9b636523744201cf))
* **held:** the early check reads a socket emit against the listener's type ([#4766](https://github.com/carrick-tools/carrick/issues/4766)) ([e880455](https://github.com/carrick-tools/carrick/commit/e88045546f0ff70c0597e69063675701f5b0d628))
* **held:** the store query and join a socket early check will read (unwired) ([#4758](https://github.com/carrick-tools/carrick/issues/4758)) ([2fcff1e](https://github.com/carrick-tools/carrick/commit/2fcff1ece66b53ba13c62d838f6d57068d6e0423))
* **hook:** the re-check confirms an early call item by its place ([#4769](https://github.com/carrick-tools/carrick/issues/4769)) ([d3af5f0](https://github.com/carrick-tools/carrick/commit/d3af5f021a5b3a964f013e32cb965eb8fc5d7719))
* **pr-result:** count edited-file rows a no-model carry did not carry (carrick[#4768](https://github.com/carrick-tools/carrick/issues/4768)) ([#4787](https://github.com/carrick-tools/carrick/issues/4787)) ([a41d0d6](https://github.com/carrick-tools/carrick/commit/a41d0d6ed433fc15966a8e52f616e44e26b5c8a9))
* **scan:** count rows an edited file did not carry, per reason ([#4749](https://github.com/carrick-tools/carrick/issues/4749)) ([#4765](https://github.com/carrick-tools/carrick/issues/4765)) ([2364e48](https://github.com/carrick-tools/carrick/commit/2364e48610a991da3e5fbb5ddf3c19d3ae1ef51b))


### Bug Fixes

* **decided-sites:** a socket receive whose label states no handler reads it from the call ([#4740](https://github.com/carrick-tools/carrick/issues/4740)) ([4dec240](https://github.com/carrick-tools/carrick/commit/4dec2409fb0aee3a95a3a941c274820b4f926fbc))
* **event-bus:** a pub/sub site the bus pass and the model both report is a stated row ([#4754](https://github.com/carrick-tools/carrick/issues/4754)) ([0b576df](https://github.com/carrick-tools/carrick/commit/0b576df3a739e2274b8cd7578cec0199b8cbce33))
* **graphql:** a clean tree states unresolved_import and drops operations no call runs (R1, P1) ([#4738](https://github.com/carrick-tools/carrick/issues/4738)) ([fba6022](https://github.com/carrick-tools/carrick/commit/fba6022b1ff19e3c116575fe7da14f434e7413b0))
* **graphql:** anchor a placed root field's type at its schema-keyed place ([#4733](https://github.com/carrick-tools/carrick/issues/4733)) ([0933f93](https://github.com/carrick-tools/carrick/commit/0933f93fb762948a1368d68056ccfda65adbc6e8))
* **hooks:** agent hooks find Carrick after a Node switch ([#4762](https://github.com/carrick-tools/carrick/issues/4762)) ([76581ff](https://github.com/carrick-tools/carrick/commit/76581ffd1b89c1389e18777968d3875464a3ac8a))
* **manifest:** a queue send with no stated scope types its payload at its request slot (T6b) ([#4625](https://github.com/carrick-tools/carrick/issues/4625)) ([f8becbc](https://github.com/carrick-tools/carrick/commit/f8becbca0a2ec76caf7a6be3f200121f265c3868))
* **pr:** a removed socket or pub/sub row served by an unread registration the PR wrote is a candidate ([#4756](https://github.com/carrick-tools/carrick/issues/4756)) ([aa8af6b](https://github.com/carrick-tools/carrick/commit/aa8af6bdb50e23a22e3b8505fcd16c78ed2eb827))
* **read-place:** a listener or subscriber entry stores the position of its message parameter ([#4751](https://github.com/carrick-tools/carrick/issues/4751)) ([d228d14](https://github.com/carrick-tools/carrick/commit/d228d1418c28e9bb9eb6c750d11291b03a99148d)), closes [#4677](https://github.com/carrick-tools/carrick/issues/4677)
* **recheck:** a socket or pub/sub mismatch states the sender's type as sent and the listener's as expected ([#4772](https://github.com/carrick-tools/carrick/issues/4772)) ([5e92394](https://github.com/carrick-tools/carrick/commit/5e923942397b30c7e13fc1ba1eb53a26d50f1b95))
* **sidecar:** a text or line anchor outside the row's own handler gives unknown (T2) ([#4727](https://github.com/carrick-tools/carrick/issues/4727)) ([6ebcd44](https://github.com/carrick-tools/carrick/commit/6ebcd448a9c0084d4e48d535cabc875a8444b6a8))
* **sidecar:** compare GraphQL fields the root record lacks or converts in the type the served schema declares ([#4732](https://github.com/carrick-tools/carrick/issues/4732)) ([229e25e](https://github.com/carrick-tools/carrick/commit/229e25e455d088e2aa8350223052edfacbc85bbb))
* **sidecar:** stop() kills a sidecar that ignores SIGTERM ([#4781](https://github.com/carrick-tools/carrick/issues/4781)) ([#4785](https://github.com/carrick-tools/carrick/issues/4785)) ([f5e4222](https://github.com/carrick-tools/carrick/commit/f5e422204002c707c8c68d73e808a467c965bd23))
* **trpc:** judge a procedure pair from the consumer's own code ([#937](https://github.com/carrick-tools/carrick/issues/937) T-B) ([#4591](https://github.com/carrick-tools/carrick/issues/4591)) ([5016ae6](https://github.com/carrick-tools/carrick/commit/5016ae6e50c94a8a743ea5717da0628a39e6b1d6))


### Refactoring

* **check-probe:** the judge's message rules are exported for the early check (no behaviour change) ([#4760](https://github.com/carrick-tools/carrick/issues/4760)) ([5e74ae2](https://github.com/carrick-tools/carrick/commit/5e74ae27312a789fa5aaa79bf5a40bee5d2567d3))
* **sidecar:** one raw-TypeScript reader of a reply's HTTP status (T1) ([#4790](https://github.com/carrick-tools/carrick/issues/4790)) ([8f88238](https://github.com/carrick-tools/carrick/commit/8f88238b1979718c23262082ca7409faf115a637))


### Documentation

* **update-check:** hook entries call the launcher, not a bare carrick ([#4763](https://github.com/carrick-tools/carrick/issues/4763)) ([c821e03](https://github.com/carrick-tools/carrick/commit/c821e0351c439280409576aa2ddf6fa97aac4118))


### CI/CD

* **plugin:** install the packed package on Node 26, the newest current line ([#4761](https://github.com/carrick-tools/carrick/issues/4761)) ([2e736e8](https://github.com/carrick-tools/carrick/commit/2e736e8d5dccd82767b549739989b4e9a4d02fc5))
* **sidecar:** the shard runner kills and names a hung test file ([#4752](https://github.com/carrick-tools/carrick/issues/4752)) ([#4757](https://github.com/carrick-tools/carrick/issues/4757)) ([da23e6a](https://github.com/carrick-tools/carrick/commit/da23e6a580cdf583f3500193630f70cd4b63c9c6))

## [0.3.161](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.160...carrick-v0.3.161) (2026-11-17)


### Bug Fixes

* **held:** an early break names what this code sends and what the caller expects ([#4688](https://github.com/carrick-tools/carrick/issues/4688)) ([#4725](https://github.com/carrick-tools/carrick/issues/4725)) ([fa26145](https://github.com/carrick-tools/carrick/commit/fa2614527c2317815a3724e6feea4117c502bbd3))

## [0.3.160](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.159...carrick-v0.3.160) (2026-11-16)


### Features

* **engine:** export the judge's GraphQL rules for the held check (S-G1) ([#4679](https://github.com/carrick-tools/carrick/issues/4679)) ([6e00de1](https://github.com/carrick-tools/carrick/commit/6e00de19bd6072afa592f2f7fca709562bf4c0f8))
* **facts:** contract line and chain line on by default; off with "0" ([#4664](https://github.com/carrick-tools/carrick/issues/4664)) ([24d1508](https://github.com/carrick-tools/carrick/commit/24d1508f41e5080b92727b430ee45c194e1ba6ba))
* **held:** fact store and check overlay for GraphQL send-form rows (L-G1a) ([#4681](https://github.com/carrick-tools/carrick/issues/4681)) ([3eed7dd](https://github.com/carrick-tools/carrick/commit/3eed7dd67d7949d6d578a069cc4950d6746d92cf))
* **held:** the held compiler arms GraphQL resolver rows; early answer joins part 2 by label (L-G1b) ([#4684](https://github.com/carrick-tools/carrick/issues/4684)) ([b941486](https://github.com/carrick-tools/carrick/commit/b941486a022b696743152f4b0bc49cc37f38e0ac))
* **local:** a hosted move rebuilds the local read model in the same run ([#4649](https://github.com/carrick-tools/carrick/issues/4649)) ([0ff143b](https://github.com/carrick-tools/carrick/commit/0ff143b226e269b3e973f4306f57d27f89b1a3a9))
* **model_carry:** carry an edited file's GraphQL, pub/sub and dispatch rows ([#4713](https://github.com/carrick-tools/carrick/issues/4713)) ([af33a43](https://github.com/carrick-tools/carrick/commit/af33a43eca3c1b6849136aa73a976cb3fae1b1b6))
* **sidecar:** word a sent type wider than the expected one (open leaf note) ([#4685](https://github.com/carrick-tools/carrick/issues/4685)) ([#4692](https://github.com/carrick-tools/carrick/issues/4692)) ([3e7e2dd](https://github.com/carrick-tools/carrick/commit/3e7e2dd1718975205a4dc065383aa2a47805577f))


### Bug Fixes

* **capture:** import a printed package type from its bare specifier ([#1855](https://github.com/carrick-tools/carrick/issues/1855)) ([#4666](https://github.com/carrick-tools/carrick/issues/4666)) ([856e4bb](https://github.com/carrick-tools/carrick/commit/856e4bb59cedddff01f404bc75e48b98cf560376))
* **engine:** exit only after stdout has drained ([#4683](https://github.com/carrick-tools/carrick/issues/4683)) ([d4c0261](https://github.com/carrick-tools/carrick/commit/d4c026107b92e7bf6cc2e840e5304d9045088702))
* **graphql:** a break the PR's own schema diff proves is introduced, not main_types_unjudged ([#4682](https://github.com/carrick-tools/carrick/issues/4682)) ([97c50bb](https://github.com/carrick-tools/carrick/commit/97c50bbd5896b920e3ab1e9e8ce82fdf5ccb93f0)), closes [#4670](https://github.com/carrick-tools/carrick/issues/4670)
* **graphql:** place a call whose generated document import is absent at the operation its name states ([#4652](https://github.com/carrick-tools/carrick/issues/4652)) ([cfac480](https://github.com/carrick-tools/carrick/commit/cfac480e29cdafe507e8b17155fa788aaa5c99b4))
* **hook:** a full re-check that ran nothing never retracts an early break ([#4678](https://github.com/carrick-tools/carrick/issues/4678)) ([607037c](https://github.com/carrick-tools/carrick/commit/607037c9411558251f89bdab6a26692d6e966e2a))
* **judge:** a field the served GraphQL schema declares and the record lacks reads unverifiable ([#4669](https://github.com/carrick-tools/carrick/issues/4669)) ([866a7e2](https://github.com/carrick-tools/carrick/commit/866a7e2e1d82c5ed5ff6bb9ec0da6bad4cd14e47))
* **local-mode:** the edit hook states only what the re-check's judge stated ([#4716](https://github.com/carrick-tools/carrick/issues/4716)) ([c13c271](https://github.com/carrick-tools/carrick/commit/c13c2713a7465ce9e1083be4ec0227d07ab30617))
* **local-mode:** the re-check lists each operation once ([#4714](https://github.com/carrick-tools/carrick/issues/4714)) ([5bbecb3](https://github.com/carrick-tools/carrick/commit/5bbecb397b378bb9e73c65799e3c275b13bb8233))
* **npm:** depend on @ts-morph/common with ts-morph's own range so yarn installs one copy ([#4719](https://github.com/carrick-tools/carrick/issues/4719)) ([#4722](https://github.com/carrick-tools/carrick/issues/4722)) ([30a952c](https://github.com/carrick-tools/carrick/commit/30a952c9527c7782e358216be8acd3cc4e3f0cf4))
* **sidecar:** a request read never takes an unrelated cast or a line's first expression ([#4709](https://github.com/carrick-tools/carrick/issues/4709)) ([#4711](https://github.com/carrick-tools/carrick/issues/4711)) ([51c4540](https://github.com/carrick-tools/carrick/commit/51c454066567e5d3ed1062918b97e9f6d7ef7efc))
* **sidecar:** a request read off the reply object answers reply_state ([#4700](https://github.com/carrick-tools/carrick/issues/4700)) ([746e390](https://github.com/carrick-tools/carrick/commit/746e3906c4d6f6e188bd937949a9319875926e70))
* **sidecar:** an open wrapper generic is not replaced by the next argument ([#4689](https://github.com/carrick-tools/carrick/issues/4689)) ([#4699](https://github.com/carrick-tools/carrick/issues/4699)) ([7354f2d](https://github.com/carrick-tools/carrick/commit/7354f2d5e97df67a0cdeab2b35d0bc6174945052))

## [0.3.159](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.158...carrick-v0.3.159) (2026-11-16)


### Features

* **boundary:** save an unparsed declaration text on the service boundary ([#4226](https://github.com/carrick-tools/carrick/issues/4226)) ([#4650](https://github.com/carrick-tools/carrick/issues/4650)) ([d6a4653](https://github.com/carrick-tools/carrick/commit/d6a46532bff8f90f3ed41bf2411c292e078ad6dd))
* **facts:** the laptop hook prints request-direction contract lines (A6-L) ([#4646](https://github.com/carrick-tools/carrick/issues/4646)) ([09ffad0](https://github.com/carrick-tools/carrick/commit/09ffad0d0dd04f565834c4cf850e757717052567))
* **recheck:** one "this service's copy is current" rule for both checks ([#4634](https://github.com/carrick-tools/carrick/issues/4634)) ([02ae5c2](https://github.com/carrick-tools/carrick/commit/02ae5c2050c93566ae8616f4d96875dd0d3de0ae))


### Bug Fixes

* **decided-sites:** the site path's name walk reads the resolver's pieces (B10-2b) ([#4582](https://github.com/carrick-tools/carrick/issues/4582)) ([2105c57](https://github.com/carrick-tools/carrick/commit/2105c57b245f93870ef70ef2782fed4a2ff2eba5))
* **held:** arm the early check only under the judge's fit options; no absent-body drop on a response ([#4640](https://github.com/carrick-tools/carrick/issues/4640)) ([40a3ef5](https://github.com/carrick-tools/carrick/commit/40a3ef57d1216ad2fba17e7f9edfd9cc054e5e77))

## [0.3.158](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.157...carrick-v0.3.158) (2026-11-15)


### Features

* **compiler engine:** judge a procedure call by the consumer's own code in the retype ([#937](https://github.com/carrick-tools/carrick/issues/937) T-A) ([#4578](https://github.com/carrick-tools/carrick/issues/4578)) ([f49ba0c](https://github.com/carrick-tools/carrick/commit/f49ba0cc04a473d78326ad699aa2a570880e0695))
* **engine:** one wire rule and the judge's tolerances for the held check; site finder action (S1) ([#4527](https://github.com/carrick-tools/carrick/issues/4527)) ([116e0e3](https://github.com/carrick-tools/carrick/commit/116e0e31c78588ff53066d2a37b17ff95d7a2f0f))
* **held:** place checks at the producer's send positions and read them in the runtime (part 3 L1 + L2) ([#4528](https://github.com/carrick-tools/carrick/issues/4528)) ([ad399c2](https://github.com/carrick-tools/carrick/commit/ad399c2eed31b02ef88bb1ca91f2b354229422eb))
* **held:** the daemon knows its build; a daemon of another build is replaced ([#4629](https://github.com/carrick-tools/carrick/issues/4629)) ([9109967](https://github.com/carrick-tools/carrick/commit/9109967cc95800f126c13a3f645edcc7c46aaaee))
* **held:** the daemon's request log names where each answer's time went ([#4563](https://github.com/carrick-tools/carrick/issues/4563)) ([2f69eac](https://github.com/carrick-tools/carrick/commit/2f69eac8aa2a7d3018be1aa47b90d3cca117adf8))
* **hook:** a dropped fact-line candidate saves its stop word ([#4607](https://github.com/carrick-tools/carrick/issues/4607)) ([67e3c51](https://github.com/carrick-tools/carrick/commit/67e3c513e038bc8428fb6bdbb6288cfb5612ddf1))
* **hook:** a similar row says which repo it is in and whether this machine has it ([#4549](https://github.com/carrick-tools/carrick/issues/4549)) ([fa0e0be](https://github.com/carrick-tools/carrick/commit/fa0e0be189ee06e2be9d05d14428de04407b7eee))
* **hooks:** one entry with an early answer; the held lane deleted (B1) ([#4623](https://github.com/carrick-tools/carrick/issues/4623)) ([a98fc96](https://github.com/carrick-tools/carrick/commit/a98fc96cacc2301d0205b2cf576abeefe8b98a91))
* **hooks:** state which index each part reads, and start the move on a new fact file (Refs [#3434](https://github.com/carrick-tools/carrick/issues/3434)) ([#4596](https://github.com/carrick-tools/carrick/issues/4596)) ([0b1db2c](https://github.com/carrick-tools/carrick/commit/0b1db2c562e96a7404397f8395691e27d364fa3f))
* **hooks:** the compiler engine's verdict rides part 2's late carrier (part 3 T9) ([#4564](https://github.com/carrick-tools/carrick/issues/4564)) ([6b888cd](https://github.com/carrick-tools/carrick/commit/6b888cda44975a7e0940dba3e173db3e1d2fc29d))
* **lister:** mark abstract construct signatures ([#4626](https://github.com/carrick-tools/carrick/issues/4626)) ([d1e7160](https://github.com/carrick-tools/carrick/commit/d1e71604e66641a006f27f9b075103ca7c6fd27a))
* **local-mode:** held-compiler request path (part 3 T5b) ([#4518](https://github.com/carrick-tools/carrick/issues/4518)) ([bd6f420](https://github.com/carrick-tools/carrick/commit/bd6f42083a86d0d40f2a59556d93233d1ab70b1f))
* **local-mode:** part 2 does not repeat a part-3 line (part 3 T7) ([#4557](https://github.com/carrick-tools/carrick/issues/4557)) ([6f026bc](https://github.com/carrick-tools/carrick/commit/6f026bc64033220335577663d6d3f092bab0cbe3))
* **local-mode:** the held compiler's line in the post-edit hook (part 3 T6) ([#4522](https://github.com/carrick-tools/carrick/issues/4522)) ([bde9f21](https://github.com/carrick-tools/carrick/commit/bde9f2115e08664a24f58230a7dad99b1522e99b))
* **request-summary:** the instance walk keeps own-factory calls (QW-2a) ([#4579](https://github.com/carrick-tools/carrick/issues/4579)) ([6e31c24](https://github.com/carrick-tools/carrick/commit/6e31c24dd20d3020aa0b4cde364dfcfe56c2d684))
* save non-budget unchecked library checks as label_unchecked ([#4162](https://github.com/carrick-tools/carrick/issues/4162)) ([#4169](https://github.com/carrick-tools/carrick/issues/4169)) ([4934ee9](https://github.com/carrick-tools/carrick/commit/4934ee93d926e0084a61af26d79e15eea165b12a))
* **scanner:** a key read off a loop head over a stated list of objects is each element's ([#4266](https://github.com/carrick-tools/carrick/issues/4266)) ([#4323](https://github.com/carrick-tools/carrick/issues/4323)) ([a298624](https://github.com/carrick-tools/carrick/commit/a29862466a4433d57486111a948f95d1664bd3e3))
* **scanner:** empty similar list when the best row scores under 0.30 ([#4551](https://github.com/carrick-tools/carrick/issues/4551)) ([f2f1b26](https://github.com/carrick-tools/carrick/commit/f2f1b26c1034ae3cce883801d6a166037d79859b))
* **scanner:** save handler_not_located on a GraphQL root field no reader places ([#3989](https://github.com/carrick-tools/carrick/issues/3989)) ([#4168](https://github.com/carrick-tools/carrick/issues/4168)) ([b5de43a](https://github.com/carrick-tools/carrick/commit/b5de43a1499b140e79767d56f26c2e103ffcb899))
* **scanner:** the value readers read block entries and functions declared in a body ([#3794](https://github.com/carrick-tools/carrick/issues/3794) T3) ([#3837](https://github.com/carrick-tools/carrick/issues/3837)) ([6061b1f](https://github.com/carrick-tools/carrick/commit/6061b1f08640a4e8de68c5d0b90322766c4b75df))


### Bug Fixes

* **call-through:** settle the fact through-row with the call-through walk ([#4078](https://github.com/carrick-tools/carrick/issues/4078)) ([#4087](https://github.com/carrick-tools/carrick/issues/4087)) ([d19beef](https://github.com/carrick-tools/carrick/commit/d19beefc30fc4bb625eb83c365549687ee80a772))
* **change-scope:** the root path resolves to the empty relative path ([#4569](https://github.com/carrick-tools/carrick/issues/4569)) ([#4577](https://github.com/carrick-tools/carrick/issues/4577)) ([4099bfe](https://github.com/carrick-tools/carrick/commit/4099bfea3170a634711a0ea64e6adf256f2fcb47))
* **compiler engine:** an RPC procedure's wire form is unknown until its transformer is ([#4402](https://github.com/carrick-tools/carrick/issues/4402)) ([#4487](https://github.com/carrick-tools/carrick/issues/4487)) ([6a6c8b8](https://github.com/carrick-tools/carrick/commit/6a6c8b8b28e5008e81ad446c1b4a3c8384a86838))
* **decided-sites:** maker-bound names read through the resolver's caller chain (B10-2c1) ([#4571](https://github.com/carrick-tools/carrick/issues/4571)) ([4d8e709](https://github.com/carrick-tools/carrick/commit/4d8e709999315cd5eb1072f870c6ce57855e7ab1))
* **discovery:** a stop in a sibling's function beside an end is saved at the call ([#4474](https://github.com/carrick-tools/carrick/issues/4474)) ([#4504](https://github.com/carrick-tools/carrick/issues/4504)) ([34db18f](https://github.com/carrick-tools/carrick/commit/34db18f4cb7365559fdc1ced7460ab141c32dcb7))
* **engine:** a root abstain reason makes a manifest entry unknown ([#4307](https://github.com/carrick-tools/carrick/issues/4307)) ([83c9e57](https://github.com/carrick-tools/carrick/commit/83c9e57439c6e98eb4bf75dbc52b9c17369830fb))
* **graphql:** one GraphQL type table per service, read from the producer's root ([#4403](https://github.com/carrick-tools/carrick/issues/4403) T-B1) ([#4447](https://github.com/carrick-tools/carrick/issues/4447)) ([3f66716](https://github.com/carrick-tools/carrick/commit/3f6671690e7fcaf3e6df593de2414e19e8c3463f))
* **held:** find_site places a value by its parent slot, not its old text ([#4556](https://github.com/carrick-tools/carrick/issues/4556)) ([#4558](https://github.com/carrick-tools/carrick/issues/4558)) ([fc37ebf](https://github.com/carrick-tools/carrick/commit/fc37ebf07aab3a114fdd8a6c458f9ae4abd30f68))
* **hooks:** a sub-agent's edit takes the fact-file path like the main session's ([#4615](https://github.com/carrick-tools/carrick/issues/4615)) ([#4615](https://github.com/carrick-tools/carrick/issues/4615)) ([722f065](https://github.com/carrick-tools/carrick/commit/722f06523963659516f02b862db36dab30a16121))
* **hooks:** print the similar-function block in a fact-file edit's own result ([#4633](https://github.com/carrick-tools/carrick/issues/4633)) ([1c6accd](https://github.com/carrick-tools/carrick/commit/1c6accde7d5d18ae70380b17e90d85112c86ddbf)), closes [#4632](https://github.com/carrick-tools/carrick/issues/4632)
* **match:** a same-name row is moved first only if it is in the score top six ([#4548](https://github.com/carrick-tools/carrick/issues/4548)) ([e54fcee](https://github.com/carrick-tools/carrick/commit/e54fcee9a022567b7573a13da20b93cfd1b5aa6a))
* **npm:** the hook's root is the one .carrick folder a check reads (carrick[#1534](https://github.com/carrick-tools/carrick/issues/1534)) ([#4593](https://github.com/carrick-tools/carrick/issues/4593)) ([af07dd7](https://github.com/carrick-tools/carrick/commit/af07dd7db525da343a8d0991a0972c5fa0667935))
* **recheck:** keep the walks of carried services the re-check's scan also writes ([#4620](https://github.com/carrick-tools/carrick/issues/4620)) ([c5a9f0d](https://github.com/carrick-tools/carrick/commit/c5a9f0d61ec2622de01f6baa4862113d096086fb))
* **request_summary:** a name slot over a lost walk says walk_lost ([#4452](https://github.com/carrick-tools/carrick/issues/4452)) ([#4488](https://github.com/carrick-tools/carrick/issues/4488)) ([53dc916](https://github.com/carrick-tools/carrick/commit/53dc916b1831632b46d85353768e133a05b3d9c4))
* **request_summary:** one answerer for a body function's value ([#4613](https://github.com/carrick-tools/carrick/issues/4613)) ([d33763a](https://github.com/carrick-tools/carrick/commit/d33763af3514a94e418b22a4586622757e2d2add))
* **request-summary:** a base-path row at a line its callers state goes (carrick[#4531](https://github.com/carrick-tools/carrick/issues/4531)) ([#4589](https://github.com/carrick-tools/carrick/issues/4589)) ([bf7d5bf](https://github.com/carrick-tools/carrick/commit/bf7d5bf867d31358d2913a89d12bc4c0f6328630))
* **request-summary:** a two-row caller states its own request (carrick[#4532](https://github.com/carrick-tools/carrick/issues/4532)) ([#4606](https://github.com/carrick-tools/carrick/issues/4606)) ([9fd01e1](https://github.com/carrick-tools/carrick/commit/9fd01e14a43523dcad2ddade1f30cf0accfb0ec0))
* **request-summary:** each spelling of a package asks its own maker (carrick[#4562](https://github.com/carrick-tools/carrick/issues/4562)) ([#4575](https://github.com/carrick-tools/carrick/issues/4575)) ([65a5fa7](https://github.com/carrick-tools/carrick/commit/65a5fa71b4b63a6a4f993c7c6bef9704ed140f26))
* **request-summary:** the declaration ask covers the siblings' members (carrick[#4445](https://github.com/carrick-tools/carrick/issues/4445) T1) ([#4481](https://github.com/carrick-tools/carrick/issues/4481)) ([3c7e45e](https://github.com/carrick-tools/carrick/commit/3c7e45e91c812ca177ab49cea0f149ac5aacfcc0))
* **scanner:** a call through a computed key on a library receiver is saved with its key's reason ([#4327](https://github.com/carrick-tools/carrick/issues/4327) T0) ([#4363](https://github.com/carrick-tools/carrick/issues/4363)) ([0bdc84d](https://github.com/carrick-tools/carrick/commit/0bdc84d8365d69d51f96a7ceb9a5fe44d73f3c4d))
* **scanner:** a guard in a loop body drops the element it skips ([#4265](https://github.com/carrick-tools/carrick/issues/4265)) ([#4322](https://github.com/carrick-tools/carrick/issues/4322)) ([6d7b836](https://github.com/carrick-tools/carrick/commit/6d7b836b09599f05a38374f131a9fd8b54719105))
* **scanner:** a lead whose name is unread says why ([#4500](https://github.com/carrick-tools/carrick/issues/4500)) ([#4550](https://github.com/carrick-tools/carrick/issues/4550)) ([250738c](https://github.com/carrick-tools/carrick/commit/250738c6277439b27e9492e4a38ae84e050c95d4))
* **scanner:** an unread procedure site makes its removed rows candidates ([#4554](https://github.com/carrick-tools/carrick/issues/4554)) ([0500517](https://github.com/carrick-tools/carrick/commit/0500517acae94f853b45db26bfbe5602a17fa53e))
* **scanner:** the held-open fold step says why it keeps a request line ([#4374](https://github.com/carrick-tools/carrick/issues/4374)) ([#4533](https://github.com/carrick-tools/carrick/issues/4533)) ([bc39ccf](https://github.com/carrick-tools/carrick/commit/bc39ccf1a3a8485be7356022891f2e11fd4ff1bf))
* **scanner:** the model row at a maker site's labelled call goes ([#4319](https://github.com/carrick-tools/carrick/issues/4319) T2) ([#4505](https://github.com/carrick-tools/carrick/issues/4505)) ([71cd8b4](https://github.com/carrick-tools/carrick/commit/71cd8b4939ec2a69ebb810c50d6a05d582cfb8ec))
* **sidecar:** a GraphQL leaf is compared and stored in its scalar's sent type ([#4403](https://github.com/carrick-tools/carrick/issues/4403) T-B2) ([#4459](https://github.com/carrick-tools/carrick/issues/4459)) ([ac525a9](https://github.com/carrick-tools/carrick/commit/ac525a9824e5115bed0f5b94ec4b9c058d9a1777))
* **trpc:** a removed procedure a client still calls states a break row ([#4559](https://github.com/carrick-tools/carrick/issues/4559)) ([a1027f8](https://github.com/carrick-tools/carrick/commit/a1027f8e4a98dce5452b5d55e0c1dfb423c409d1))
* **url-normalizer:** an expression path segment keeps its true row ([#4514](https://github.com/carrick-tools/carrick/issues/4514) T1) ([#4523](https://github.com/carrick-tools/carrick/issues/4523)) ([96a4308](https://github.com/carrick-tools/carrick/commit/96a4308c7ca0a9cd7cccd9cdfcb6a941775a1a67))


### Performance

* **held:** no twin pass after a request that changed no text ([#4567](https://github.com/carrick-tools/carrick/issues/4567)) ([604e236](https://github.com/carrick-tools/carrick/commit/604e2366ebf8f361924483201f872e44b2310367))
* **held:** the twin pass asks the compiler for all armed files at once ([#4568](https://github.com/carrick-tools/carrick/issues/4568)) ([1180f44](https://github.com/carrick-tools/carrick/commit/1180f44ee306111e51f32cb5c229a0c94e951038))
* **hook:** run the post-edit probe beside the fact lines ([#4594](https://github.com/carrick-tools/carrick/issues/4594)) ([1ca6194](https://github.com/carrick-tools/carrick/commit/1ca61948b3ab9a43bc0f0dac74eb5a140daa8e68))
* **local-mode:** one --each probe reads once ([#4389](https://github.com/carrick-tools/carrick/issues/4389)) ([#4507](https://github.com/carrick-tools/carrick/issues/4507)) ([3606814](https://github.com/carrick-tools/carrick/commit/3606814ceef21eeb3ceb3a013974d2f60ae5d643))


### CI/CD

* rebalance Rust test shards and install nextest from a pinned binary ([#4566](https://github.com/carrick-tools/carrick/issues/4566)) ([2c6230d](https://github.com/carrick-tools/carrick/commit/2c6230dc0d87c4d66d972f3e60de0e1f9a0bacc1))
* shed the slowest Rust test shards onto the lightest ([#4580](https://github.com/carrick-tools/carrick/issues/4580)) ([0e447de](https://github.com/carrick-tools/carrick/commit/0e447dec489aac1375f4d70c3c41f4123d9b2474))

## [0.3.157](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.156...carrick-v0.3.157) (2026-11-14)


### Features

* **compiler engine:** a schema-validated request names its schema's declaration ([#2148](https://github.com/carrick-tools/carrick/issues/2148) H3) ([#4417](https://github.com/carrick-tools/carrick/issues/4417)) ([2b3d12a](https://github.com/carrick-tools/carrick/commit/2b3d12ae3b7f840d40c9279fbabf4b5f2411fced))
* **match:** wasm SimilarRanker for find_similar ([#3490](https://github.com/carrick-tools/carrick/issues/3490) T5) ([#4424](https://github.com/carrick-tools/carrick/issues/4424)) ([cc6b809](https://github.com/carrick-tools/carrick/commit/cc6b809f5d97d7aad0182f38deff9f84c5c9aa50))
* **release:** ship the type reasons list with the pinned matcher ([#4231](https://github.com/carrick-tools/carrick/issues/4231) T2b) ([#4317](https://github.com/carrick-tools/carrick/issues/4317)) ([e72406c](https://github.com/carrick-tools/carrick/commit/e72406c9353e8485a8ebe95ebd6deff892fc0f0f))
* **sidecar:** one list of type reasons, read by the engine and Rust (carrick[#4231](https://github.com/carrick-tools/carrick/issues/4231)) ([#4313](https://github.com/carrick-tools/carrick/issues/4313)) ([6a24210](https://github.com/carrick-tools/carrick/commit/6a24210f74fda3da45c0c819886e6dd0058948a3))


### Bug Fixes

* a walk that wrote no rows is stated on the boundary ([#4247](https://github.com/carrick-tools/carrick/issues/4247)) ([#4267](https://github.com/carrick-tools/carrick/issues/4267)) ([1ab9572](https://github.com/carrick-tools/carrick/commit/1ab957281c0b2a05d2fce015169c5a76d7da8fd6))
* **check:** an edit in a repo below its git top is read by its service ([#4390](https://github.com/carrick-tools/carrick/issues/4390)) ([#4407](https://github.com/carrick-tools/carrick/issues/4407)) ([ae4c828](https://github.com/carrick-tools/carrick/commit/ae4c828ca0c87d7ad4d1927e1828c669677b5867))
* **check:** an edited file in no service's directory is re-checked for the services that read it ([#4412](https://github.com/carrick-tools/carrick/issues/4412)) ([#4432](https://github.com/carrick-tools/carrick/issues/4432)) ([aeec991](https://github.com/carrick-tools/carrick/commit/aeec99127ed57b6f8c9ec7f49adeb7f1009d533b))
* **check:** check --changed checks a changed file in no service's roots that a service imports ([#4412](https://github.com/carrick-tools/carrick/issues/4412) T2) ([#4448](https://github.com/carrick-tools/carrick/issues/4448)) ([4f69af2](https://github.com/carrick-tools/carrick/commit/4f69af2a40be88cfcc1f791e1642f2bc92fcdc2f))
* **facts:** a repo of several services is mapped by the refresh ([#4455](https://github.com/carrick-tools/carrick/issues/4455)) ([#4457](https://github.com/carrick-tools/carrick/issues/4457)) ([56b459d](https://github.com/carrick-tools/carrick/commit/56b459d67f5cbe3e9e03f39a86d577bad19f9d42))
* **formatter:** the delta flags a removal from marked rows only ([#4292](https://github.com/carrick-tools/carrick/issues/4292) T2) ([#4352](https://github.com/carrick-tools/carrick/issues/4352)) ([f904f6a](https://github.com/carrick-tools/carrick/commit/f904f6a18e7e872d02af95690df6b2aefec3c402))
* **hook:** the Bash hook writes a post-bash timing row through timed ([#4415](https://github.com/carrick-tools/carrick/issues/4415)) ([#4435](https://github.com/carrick-tools/carrick/issues/4435)) ([3ddaa91](https://github.com/carrick-tools/carrick/commit/3ddaa917eef527fda96ff7dc33270f60ea09bb85))
* **request-summary:** a maker-bound name decided in a sibling file is read there ([#4471](https://github.com/carrick-tools/carrick/issues/4471)) ([07fb340](https://github.com/carrick-tools/carrick/commit/07fb34047e58661ca4625f4735cc141b9464199a))
* **request-summary:** pooled maker values at two calls state the resolver's reason ([#4450](https://github.com/carrick-tools/carrick/issues/4450)) ([e4ffe0c](https://github.com/carrick-tools/carrick/commit/e4ffe0c022c635591a653fd07d9f354e1cff5982))
* **scanner:** a lost walk's sites say walk_lost ([#4437](https://github.com/carrick-tools/carrick/issues/4437)) ([bb73df9](https://github.com/carrick-tools/carrick/commit/bb73df9bb73151e64b16376868d314a3ec230114))
* **site_rows:** a fact replaces a same-key base-path row at its call ([#4434](https://github.com/carrick-tools/carrick/issues/4434)) ([#4465](https://github.com/carrick-tools/carrick/issues/4465)) ([84e4a13](https://github.com/carrick-tools/carrick/commit/84e4a137d5db6e1cfe429a0d5516a214e301e3f7))
* **site_rows:** a fact replaces the old-path rows of its own request ([#4436](https://github.com/carrick-tools/carrick/issues/4436)) ([b106961](https://github.com/carrick-tools/carrick/commit/b106961442b6e1083355242c2b5fdbe8cfbc1640))


### Refactoring

* **check:** the similar-function ranker can be written and read back ([#4034](https://github.com/carrick-tools/carrick/issues/4034) T3-2) ([#4438](https://github.com/carrick-tools/carrick/issues/4438)) ([3f883ca](https://github.com/carrick-tools/carrick/commit/3f883ca363e9afed7a5889b4ea8cdbafa61e89a3))
* **scanner:** Default for InferredType, ApiEndpointDetails, ResolvedEndpoint ([#4320](https://github.com/carrick-tools/carrick/issues/4320)) ([#4321](https://github.com/carrick-tools/carrick/issues/4321)) ([a704c8f](https://github.com/carrick-tools/carrick/commit/a704c8f1c5a795000c4cd6ea025a4f918173981b))


### Performance

* **local-mode:** the probe times each step and copies no blob ([#4426](https://github.com/carrick-tools/carrick/issues/4426)) ([aba4e35](https://github.com/carrick-tools/carrick/commit/aba4e35700ec6d57b4593fd10555068c2a79e19f)), closes [#4034](https://github.com/carrick-tools/carrick/issues/4034)


### Documentation

* **local-mode:** a shared file's re-check reads its readers ([#4412](https://github.com/carrick-tools/carrick/issues/4412)) ([#4475](https://github.com/carrick-tools/carrick/issues/4475)) ([4bd8145](https://github.com/carrick-tools/carrick/commit/4bd8145168357600b8e850e071cd038cc16920ee))
* the edit hook lists the functions a new function may already exist as ([#4386](https://github.com/carrick-tools/carrick/issues/4386)) ([6bb76cc](https://github.com/carrick-tools/carrick/commit/6bb76cc05ae9e0fb3325f7792403bdd0be5cbca6))


### CI/CD

* resolve "latest" to the newest release that carries the Linux asset ([#4454](https://github.com/carrick-tools/carrick/issues/4454)) ([563e9bd](https://github.com/carrick-tools/carrick/commit/563e9bd7c0084f3c597bed90e228b69d0bd93e97)), closes [#4451](https://github.com/carrick-tools/carrick/issues/4451)

## [0.3.156](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.155...carrick-v0.3.156) (2026-11-14)


### Features

* += of literal text on a URL local reads per way (S8 T3) ([#4214](https://github.com/carrick-tools/carrick/issues/4214)) ([5c51df6](https://github.com/carrick-tools/carrick/commit/5c51df6a494f07acd117e5830fc3ab12db263afd))
* **check:** PR run lists what each added function may already exist as (cloud[#3490](https://github.com/carrick-tools/carrick/issues/3490) T3a) ([#4409](https://github.com/carrick-tools/carrick/issues/4409)) ([ed34d46](https://github.com/carrick-tools/carrick/commit/ed34d46d3c5a0446474b8c4e942d4f8fb42541cb))
* **compiler engine:** every answer names the declared home of the type it printed ([#2148](https://github.com/carrick-tools/carrick/issues/2148) H1) ([#4338](https://github.com/carrick-tools/carrick/issues/4338)) ([8cd419e](https://github.com/carrick-tools/carrick/commit/8cd419ea8a5f4017af5df83ba4f1eef21e4c8106))
* **engine:** one writer stores the place of every value ask (carrick[#4244](https://github.com/carrick-tools/carrick/issues/4244) T1) ([#4254](https://github.com/carrick-tools/carrick/issues/4254)) ([52048a9](https://github.com/carrick-tools/carrick/commit/52048a9b680b8e1eea6e42043864641d0e770a6e))
* **facts:** print the contract line on an edit behind CARRICK_CONTRACT_LINES ([#4225](https://github.com/carrick-tools/carrick/issues/4225)) ([91a09e2](https://github.com/carrick-tools/carrick/commit/91a09e2aa19584b66b7ff8e77ec5b43009bb5ea2))
* **facts:** store contract rows behind an opt-in switch ([#4223](https://github.com/carrick-tools/carrick/issues/4223)) ([d8d5ad8](https://github.com/carrick-tools/carrick/commit/d8d5ad85aaec04e30ec554b08ec22265a79efb6a))
* **hook:** the edit lists the indexed functions a new function may already exist as ([#3490](https://github.com/carrick-tools/carrick/issues/3490) T2) ([#4364](https://github.com/carrick-tools/carrick/issues/4364)) ([d46726a](https://github.com/carrick-tools/carrick/commit/d46726a323b333a659ef232412eb04e294df7589))
* **match:** one ranker for which indexed function a new function looks like ([#3490](https://github.com/carrick-tools/carrick/issues/3490) T1) ([#4351](https://github.com/carrick-tools/carrick/issues/4351)) ([d9f10e9](https://github.com/carrick-tools/carrick/commit/d9f10e955fb60b37e3dda6c2bb9060046869e09f))
* **npm:** a Read answers from the fact file (T5) ([#4131](https://github.com/carrick-tools/carrick/issues/4131)) ([f9e62fe](https://github.com/carrick-tools/carrick/commit/f9e62fee1ff77ac79113137414aaec003836dc79))
* **npm:** at most three fact lines per action (T2) ([#4130](https://github.com/carrick-tools/carrick/issues/4130)) ([fde9af9](https://github.com/carrick-tools/carrick/commit/fde9af9e38574bd9ca3b1679cc523bb974acd601))
* **npm:** chain line behind CARRICK_CHAIN_LINES (chain rows N3) ([#4261](https://github.com/carrick-tools/carrick/issues/4261)) ([1478dfe](https://github.com/carrick-tools/carrick/commit/1478dfe3aafbef1fc8e6ace134ea429500dad663))
* **request-summary:** read a key no spread source writes as absent (R-SP) ([#3856](https://github.com/carrick-tools/carrick/issues/3856)) ([958ea04](https://github.com/carrick-tools/carrick/commit/958ea04ebc5b2b9aa3d06b649bad7a3c321b186a))
* **scanner:** a producer entry stores each value its answer read ([#4244](https://github.com/carrick-tools/carrick/issues/4244) T3b) ([#4342](https://github.com/carrick-tools/carrick/issues/4342)) ([571177c](https://github.com/carrick-tools/carrick/commit/571177c22bae86611454f78d6df6e137f32a6a2d))
* **scanner:** a route registered in a loop over a stated list is one route per element ([#2093](https://github.com/carrick-tools/carrick/issues/2093) T1) ([#4251](https://github.com/carrick-tools/carrick/issues/4251)) ([acb866d](https://github.com/carrick-tools/carrick/commit/acb866d838e7d05a5a3f67cac3aa6555fad3ae1f))
* **scanner:** a socket event in a loop over a stated list is one row per element ([#4245](https://github.com/carrick-tools/carrick/issues/4245), socket half) ([#4326](https://github.com/carrick-tools/carrick/issues/4326)) ([b3d0183](https://github.com/carrick-tools/carrick/commit/b3d0183e51075fa6b5dd68a3b5fd84a0ce7d64c6))
* **scanner:** one pass stores the declared home of every type entry ([#2148](https://github.com/carrick-tools/carrick/issues/2148) H2) ([#4385](https://github.com/carrick-tools/carrick/issues/4385)) ([cf60ac2](https://github.com/carrick-tools/carrick/commit/cf60ac22a7ad29cc3ae041bab8737c97145c377d))
* **types:** add bound_by_callers and body_member_undecided reason words (S0) ([#4234](https://github.com/carrick-tools/carrick/issues/4234)) ([d8997ac](https://github.com/carrick-tools/carrick/commit/d8997ac1399522fb31e566ed425d46b15ea575f1))
* **types:** the compiler engine names the nodes each answer read ([#4244](https://github.com/carrick-tools/carrick/issues/4244) T3a) ([#4302](https://github.com/carrick-tools/carrick/issues/4302)) ([d8a32f3](https://github.com/carrick-tools/carrick/commit/d8a32f37dc0ce0e8c75b710bc64b222be8abdd3c))


### Bug Fixes

* a blob without imported_handlers reads (carrick[#4253](https://github.com/carrick-tools/carrick/issues/4253) step 1) ([#4284](https://github.com/carrick-tools/carrick/issues/4284)) ([c7e66c3](https://github.com/carrick-tools/carrick/commit/c7e66c38a7bdc21a37992d5fd780f6b62cb30fe9))
* a call that writes no body argument states no_request_body from that fact ([#4165](https://github.com/carrick-tools/carrick/issues/4165)) ([#4233](https://github.com/carrick-tools/carrick/issues/4233)) ([3e48c0c](https://github.com/carrick-tools/carrick/commit/3e48c0ca852c3956695ef58f0df8c38602750325))
* a closed options literal below the deciding call states the body key unwritten ([#4294](https://github.com/carrick-tools/carrick/issues/4294)) ([#4332](https://github.com/carrick-tools/carrick/issues/4332)) ([ea19630](https://github.com/carrick-tools/carrick/commit/ea1963088f6d7de9fb2cbea9a6ac786e833a9a47))
* a failed main side counts the removals it could not check ([#4292](https://github.com/carrick-tools/carrick/issues/4292) T3) ([#4353](https://github.com/carrick-tools/carrick/issues/4353)) ([65c4579](https://github.com/carrick-tools/carrick/commit/65c4579f7292dd18d3d67b989208bd49fec436fa))
* a generic function's own row answers bound_by_callers ([#4164](https://github.com/carrick-tools/carrick/issues/4164), [#4201](https://github.com/carrick-tools/carrick/issues/4201)) ([#4241](https://github.com/carrick-tools/carrick/issues/4241)) ([214ef37](https://github.com/carrick-tools/carrick/commit/214ef375b7987f43320876b6319df95f50f55d47))
* a GET call that sends no body states no_request_body, not not_located ([#4163](https://github.com/carrick-tools/carrick/issues/4163)) ([e7b2c5f](https://github.com/carrick-tools/carrick/commit/e7b2c5f263fc43a913e8ea8292e5f7fc4c70622d))
* a hand-back caller gets one response type whoever owns its row ([#4196](https://github.com/carrick-tools/carrick/issues/4196)) ([#4209](https://github.com/carrick-tools/carrick/issues/4209)) ([271ef75](https://github.com/carrick-tools/carrick/commit/271ef7504e4aff2c0615054c37ef8cf81cdfd69e))
* a key carried through a parameter its function writes onto is not stated unwritten ([#4329](https://github.com/carrick-tools/carrick/issues/4329)) ([9aadf47](https://github.com/carrick-tools/carrick/commit/9aadf474b369b4116c935c422e6e85e8c0b3c875))
* a registration's request body follows the member read off a cast ([#4212](https://github.com/carrick-tools/carrick/issues/4212)) ([#4236](https://github.com/carrick-tools/carrick/issues/4236)) ([454357b](https://github.com/carrick-tools/carrick/commit/454357b542e5a5b112fa087fd45490efacf97f22))
* a route the model names at a factory call stands at the registration on its line ([#4271](https://github.com/carrick-tools/carrick/issues/4271)) ([#4316](https://github.com/carrick-tools/carrick/issues/4316)) ([54a0964](https://github.com/carrick-tools/carrick/commit/54a0964db516f2ddc03df02921942b6b13919421))
* a through site's request type is the body its wrapper builds ([#4128](https://github.com/carrick-tools/carrick/issues/4128)) ([#4156](https://github.com/carrick-tools/carrick/issues/4156)) ([9900e5a](https://github.com/carrick-tools/carrick/commit/9900e5a481902bad6302e3d5eaf0bb8468156bc7))
* callers of a removed param route held by a literal sibling are a lost pairing ([#4303](https://github.com/carrick-tools/carrick/issues/4303)) ([c6d22cc](https://github.com/carrick-tools/carrick/commit/c6d22ccc322b2803aa09703eee23dfc07820eca8))
* callers the summaries do not compose are checked against their fact rows ([#4127](https://github.com/carrick-tools/carrick/issues/4127)) ([#4150](https://github.com/carrick-tools/carrick/issues/4150)) ([bd5c3e8](https://github.com/carrick-tools/carrick/commit/bd5c3e8193512a46ac9464e28eaf8616e0efd717))
* **capture:** an unanswered route request takes the unknown placeholder, never the registration call's type (closes [#4204](https://github.com/carrick-tools/carrick/issues/4204), [#4079](https://github.com/carrick-tools/carrick/issues/4079)) ([#4211](https://github.com/carrick-tools/carrick/issues/4211)) ([b98661f](https://github.com/carrick-tools/carrick/commit/b98661f9cda2958c12c3a3e0c701a59c6355c6a8))
* **check:** the edit probe never walks every service's imports ([#4034](https://github.com/carrick-tools/carrick/issues/4034)) ([#4392](https://github.com/carrick-tools/carrick/issues/4392)) ([7479437](https://github.com/carrick-tools/carrick/commit/74794379076791a1915c9a6723c2dbde446f787a))
* **compiler engine:** a call on an array or a promise is no route registration ([#4379](https://github.com/carrick-tools/carrick/issues/4379)) ([#4394](https://github.com/carrick-tools/carrick/issues/4394)) ([7b370bf](https://github.com/carrick-tools/carrick/commit/7b370bfa565fe6c411e2d19b3be960e38feb0339))
* **compiler engine:** a line-only ask reads the registration its route path names ([#4381](https://github.com/carrick-tools/carrick/issues/4381)) ([#4393](https://github.com/carrick-tools/carrick/issues/4393)) ([6db4bcb](https://github.com/carrick-tools/carrick/commit/6db4bcb54d685605df4ce183ee7eea33d453fbc8))
* **compiler engine:** a span at a registration reads its handler, never the call or its arguments ([#4080](https://github.com/carrick-tools/carrick/issues/4080)) ([#4276](https://github.com/carrick-tools/carrick/issues/4276)) ([7a43640](https://github.com/carrick-tools/carrick/commit/7a4364077a94143e6d49ddf45c04c881b2af61cc))
* **compiler engine:** store an HTTP payload's sending side in JSON wire form ([#4280](https://github.com/carrick-tools/carrick/issues/4280)) ([d153b7a](https://github.com/carrick-tools/carrick/commit/d153b7a8b955f8784fd4b9c48a6a1332e2246bb1))
* customer text says compiler engine, not sidecar ([#4221](https://github.com/carrick-tools/carrick/issues/4221)) ([#4242](https://github.com/carrick-tools/carrick/issues/4242)) ([d72ec7d](https://github.com/carrick-tools/carrick/commit/d72ec7d6879efb6083a84bb68a3c89606fa66fec))
* **engine:** a held service keeps its stored position rows ([#4183](https://github.com/carrick-tools/carrick/issues/4183)) ([#4216](https://github.com/carrick-tools/carrick/issues/4216)) ([3df7728](https://github.com/carrick-tools/carrick/commit/3df7728c39ef17a786a9b20027f56d319a5919c8))
* **engine:** a late type loss keeps the stored typed index ([#3992](https://github.com/carrick-tools/carrick/issues/3992)) ([#4147](https://github.com/carrick-tools/carrick/issues/4147)) ([e26731e](https://github.com/carrick-tools/carrick/commit/e26731eb92860e34955a631367d43acef3d644a8))
* **engine:** re-analyse a memory death under the service's cap at the run's cap in every mode ([#4180](https://github.com/carrick-tools/carrick/issues/4180)) ([#4182](https://github.com/carrick-tools/carrick/issues/4182)) ([fdd6aa2](https://github.com/carrick-tools/carrick/commit/fdd6aa2c1e76ced5ca1e36d1a33c775acec39097))
* **engine:** the workspace join takes each pair's stored outcome, so check --changed prints the retype's break ([#3884](https://github.com/carrick-tools/carrick/issues/3884)) ([#3899](https://github.com/carrick-tools/carrick/issues/3899)) ([e5cba2e](https://github.com/carrick-tools/carrick/commit/e5cba2e03c773df0a006819721cb441daf1955e3))
* **match:** a call placeholder over a route literal loses the tie and cannot outvote the literals it confirms ([#4262](https://github.com/carrick-tools/carrick/issues/4262)) ([#4281](https://github.com/carrick-tools/carrick/issues/4281)) ([3f45eac](https://github.com/carrick-tools/carrick/commit/3f45eac081d1710838273865cbae21d84e1012ec))
* **match:** a named wildcard route is a catch-all ([#4205](https://github.com/carrick-tools/carrick/issues/4205)) ([#4240](https://github.com/carrick-tools/carrick/issues/4240)) ([6bf745c](https://github.com/carrick-tools/carrick/commit/6bf745c785bdc5932a550ad769cfda6c0c28dd84))
* **match:** similar ranker breaks score ties by a total order ([#4411](https://github.com/carrick-tools/carrick/issues/4411)) ([cc48965](https://github.com/carrick-tools/carrick/commit/cc48965b676364fe0aa709c08a31bb5a57abfb2c))
* **npm:** the edit hook's source scan reads eleven more shapes ([#4279](https://github.com/carrick-tools/carrick/issues/4279)) ([2bccce9](https://github.com/carrick-tools/carrick/commit/2bccce924a19a535115eac3e2658b0028871dcff))
* **npm:** the edit hook's source scan reads JSX attribute elements, tag comments and generic get/set ([#4264](https://github.com/carrick-tools/carrick/issues/4264)) ([c41fcb6](https://github.com/carrick-tools/carrick/commit/c41fcb6e1f3799857ce794aa5f5f81eafe7ce393))
* **npm:** the hook says nothing for a deleted file the index holds no rows for ([#4287](https://github.com/carrick-tools/carrick/issues/4287)) ([8c6093f](https://github.com/carrick-tools/carrick/commit/8c6093fd32f9a5851f3d747a287eae471eb03bc2))
* removed.service names the removed side's service (carrick[#4292](https://github.com/carrick-tools/carrick/issues/4292) T1) ([#4339](https://github.com/carrick-tools/carrick/issues/4339)) ([0dfe832](https://github.com/carrick-tools/carrick/commit/0dfe8324e7edf5384fbd2786de06965866a58e8a))
* **request-summary:** a URL local written more than once is read one way per write ([#3833](https://github.com/carrick-tools/carrick/issues/3833)) ([f526b1d](https://github.com/carrick-tools/carrick/commit/f526b1d4fcf6267a2887f129fe1bca24482ad44a))
* **request-summary:** callers decide the parameter tests on the path to a request ([#4093](https://github.com/carrick-tools/carrick/issues/4093)) ([#4217](https://github.com/carrick-tools/carrick/issues/4217)) ([9a9d0b4](https://github.com/carrick-tools/carrick/commit/9a9d0b4e3a194eaf8f8856876ec9c7fa3c004a2f))
* **request-summary:** never state value_never_bound for a parameter of a function run only through a value ([#4025](https://github.com/carrick-tools/carrick/issues/4025)) ([#4167](https://github.com/carrick-tools/carrick/issues/4167)) ([dfc7616](https://github.com/carrick-tools/carrick/commit/dfc7616adb3e34473a32cde2dc0a85d9dc84a6ce))
* **request-summary:** read new URL(input, base) by the URL standard in one reader ([#4124](https://github.com/carrick-tools/carrick/issues/4124)) ([#4152](https://github.com/carrick-tools/carrick/issues/4152)) ([925b085](https://github.com/carrick-tools/carrick/commit/925b0856492e63baff65a1c37bcbf874ddfe2661))
* save library sites read and dropped as unread sites ([#3947](https://github.com/carrick-tools/carrick/issues/3947), [#3946](https://github.com/carrick-tools/carrick/issues/3946)) ([#4146](https://github.com/carrick-tools/carrick/issues/4146)) ([93bb164](https://github.com/carrick-tools/carrick/commit/93bb164da627a58d083acc918d490685d486662d))
* **scanner:** a choice handed to a callee that builds the message name is no whole name ([#4365](https://github.com/carrick-tools/carrick/issues/4365)) ([#4368](https://github.com/carrick-tools/carrick/issues/4368)) ([fc4fcad](https://github.com/carrick-tools/carrick/commit/fc4fcad18bd99cf162b2b4115b1b27d1c98384e5))
* **scanner:** a loop variable over a stated list is one message name per element ([#4245](https://github.com/carrick-tools/carrick/issues/4245)) ([#4388](https://github.com/carrick-tools/carrick/issues/4388)) ([fd82d6b](https://github.com/carrick-tools/carrick/commit/fd82d6b50f90dc27179bc2dbba5def3bebba1f9c))
* **scanner:** a model row over an unread URL states no relative base ([#4171](https://github.com/carrick-tools/carrick/issues/4171)) ([#4228](https://github.com/carrick-tools/carrick/issues/4228)) ([455c69a](https://github.com/carrick-tools/carrick/commit/455c69aa118e33cd061f768f232e3c1cc339fb14))
* **scanner:** drop a stop beside a row only when the code decided that row ([#4208](https://github.com/carrick-tools/carrick/issues/4208)) ([cdb3dd2](https://github.com/carrick-tools/carrick/commit/cdb3dd268981f051e8114f3b15f2c8cc289363ab))
* **scanner:** one record of a function handed on as a value ([#4176](https://github.com/carrick-tools/carrick/issues/4176) T1) ([#4268](https://github.com/carrick-tools/carrick/issues/4268)) ([568bef2](https://github.com/carrick-tools/carrick/commit/568bef23279359bed2fd5227f5834176d6c05f38))
* **scanner:** place an imported handler in its declaring file ([#4244](https://github.com/carrick-tools/carrick/issues/4244) T4) ([#4257](https://github.com/carrick-tools/carrick/issues/4257)) ([21182ba](https://github.com/carrick-tools/carrick/commit/21182ba16b517077de0569f989d13737e46f1c33))
* **scanner:** save an unanswered site question on a row's line as an unread site ([#4143](https://github.com/carrick-tools/carrick/issues/4143)) ([f412038](https://github.com/carrick-tools/carrick/commit/f412038cf71f8503e6bc03f5a43c994ca17b0ce5))
* **scanner:** the handed walk reads the one handed record ([#4176](https://github.com/carrick-tools/carrick/issues/4176) T2) ([#4290](https://github.com/carrick-tools/carrick/issues/4290)) ([2c69156](https://github.com/carrick-tools/carrick/commit/2c691568ce2acd521b6c91e8982bac45927550c5))
* **sidecar:** a call-result anchor binds only a call ([#4232](https://github.com/carrick-tools/carrick/issues/4232)) ([#4235](https://github.com/carrick-tools/carrick/issues/4235)) ([ec147e2](https://github.com/carrick-tools/carrick/commit/ec147e2ec408247fde528a178374b848c635c3c1))
* **sidecar:** a default-exported type is anchored by its declared name ([#4359](https://github.com/carrick-tools/carrick/issues/4359)) ([#4400](https://github.com/carrick-tools/carrick/issues/4400)) ([402ef9c](https://github.com/carrick-tools/carrick/commit/402ef9c51b1226c69e5ed920daaf7d219d7cbfba))
* **sidecar:** a hand-back member filled from a text read states no JSON contract ([#4288](https://github.com/carrick-tools/carrick/issues/4288)) ([#4298](https://github.com/carrick-tools/carrick/issues/4298)) ([fbe1b70](https://github.com/carrick-tools/carrick/commit/fbe1b705d1f2e2e9466af7888f6a18f60e8dfec3))
* **sidecar:** a located status-only call on the reply names no body ([#4300](https://github.com/carrick-tools/carrick/issues/4300)) ([#4337](https://github.com/carrick-tools/carrick/issues/4337)) ([94a4dd9](https://github.com/carrick-tools/carrick/commit/94a4dd962522bab660f838f51956f6d180605536))
* **sidecar:** a returned send of a repository-declared reply reads the sent value ([#4283](https://github.com/carrick-tools/carrick/issues/4283)) ([#4299](https://github.com/carrick-tools/carrick/issues/4299)) ([63849c4](https://github.com/carrick-tools/carrick/commit/63849c46a152dc635f78ba528f7199eb9df95333))
* **sidecar:** a returned send that hands back the reply reads the sent value ([#4269](https://github.com/carrick-tools/carrick/issues/4269)) ([#4282](https://github.com/carrick-tools/carrick/issues/4282)) ([da828c1](https://github.com/carrick-tools/carrick/commit/da828c14874fdf2ebfc6d9e1e7d3134d03211b2b))
* **sidecar:** a wrapper's hand-back object is not the response body ([#4185](https://github.com/carrick-tools/carrick/issues/4185)) ([#4192](https://github.com/carrick-tools/carrick/issues/4192)) ([54ca9cb](https://github.com/carrick-tools/carrick/commit/54ca9cb927c7406797cdef0e4580ab0305128968))
* **sidecar:** call_result reads an open type parameter through through_call ([#4375](https://github.com/carrick-tools/carrick/issues/4375)) ([#4387](https://github.com/carrick-tools/carrick/issues/4387)) ([a757caf](https://github.com/carrick-tools/carrick/commit/a757caff3ad92616916c76836a9cb90253c9624b))
* **sidecar:** error and redirect only returns decide no_success_payload ([#4148](https://github.com/carrick-tools/carrick/issues/4148)) ([#4149](https://github.com/carrick-tools/carrick/issues/4149)) ([3e1d2a2](https://github.com/carrick-tools/carrick/commit/3e1d2a2f79d95ea9217913551ff282c558ffdb26))
* **sidecar:** npm test runs every top-level test file, same list as CI ([#4310](https://github.com/carrick-tools/carrick/issues/4310)) ([#4312](https://github.com/carrick-tools/carrick/issues/4312)) ([47f8eea](https://github.com/carrick-tools/carrick/commit/47f8eea0a215bfc0ac28268aa50de3d431f2cfe3))
* **sidecar:** one status-only shape; every registration on the ask's line ([#4341](https://github.com/carrick-tools/carrick/issues/4341), [#4309](https://github.com/carrick-tools/carrick/issues/4309)) ([#4383](https://github.com/carrick-tools/carrick/issues/4383)) ([5670672](https://github.com/carrick-tools/carrick/commit/5670672538750b4466de786b9f7d51c23bb33f78))
* **sidecar:** read a conditional JSON.stringify request body through each arm ([#4308](https://github.com/carrick-tools/carrick/issues/4308)) ([bbc8806](https://github.com/carrick-tools/carrick/commit/bbc8806c24a2bdd33451c0f919f373a36427f1ce))
* **signature:** store a signature on one line with its member separators (carrick[#4248](https://github.com/carrick-tools/carrick/issues/4248)) ([#4263](https://github.com/carrick-tools/carrick/issues/4263)) ([46ee8ca](https://github.com/carrick-tools/carrick/commit/46ee8cad2c37e095af4297f4a8ab7606b0b41cb9))
* **site-payloads:** a caller row takes the body slot of the site that yielded to it ([#4295](https://github.com/carrick-tools/carrick/issues/4295)) ([be332a6](https://github.com/carrick-tools/carrick/commit/be332a65bf2d894e93d18af08e625ceddc2ad839))
* tell the answer from the map by a boundary on stdout ([#4357](https://github.com/carrick-tools/carrick/issues/4357)) ([#4369](https://github.com/carrick-tools/carrick/issues/4369)) ([cea2002](https://github.com/carrick-tools/carrick/commit/cea2002bb1c81576f6eea6e38e3d02c8acbd14e2))
* the CARRICK_OUTPUT_JSON output carries the unread site keys ([#4144](https://github.com/carrick-tools/carrick/issues/4144)) ([0673ade](https://github.com/carrick-tools/carrick/commit/0673ade98226088245e97dbbc6cb1f9695896e3c))
* the library reader logs and saves its sites when no compiler engine ran ([#3948](https://github.com/carrick-tools/carrick/issues/3948)) ([#4158](https://github.com/carrick-tools/carrick/issues/4158)) ([9cdbd24](https://github.com/carrick-tools/carrick/commit/9cdbd24018520307b42168e4d4f80720130dba44))
* the site fold asks is_candidate whether a row is a fact ([#4170](https://github.com/carrick-tools/carrick/issues/4170)) ([#4224](https://github.com/carrick-tools/carrick/issues/4224)) ([f4d944e](https://github.com/carrick-tools/carrick/commit/f4d944e994c37052768a8d1dd3001622f7c49138))
* **types:** a dead result ask publishes its labelled calls unread, not as the envelope ([#4154](https://github.com/carrick-tools/carrick/issues/4154)) ([#4173](https://github.com/carrick-tools/carrick/issues/4173)) ([d059fd9](https://github.com/carrick-tools/carrick/commit/d059fd9a9ff6c7d6231e7b4c0a951219ac30906c))
* **unread:** a dead declaration ask saves the calls it would have decided unanswered ([#4160](https://github.com/carrick-tools/carrick/issues/4160)) ([f259af3](https://github.com/carrick-tools/carrick/commit/f259af33fa859b21cfcf699a21299fb934feb739))
* **unread:** sites a dead scope check leaves open say unanswered ([#4155](https://github.com/carrick-tools/carrick/issues/4155)) ([#4177](https://github.com/carrick-tools/carrick/issues/4177)) ([e699fc6](https://github.com/carrick-tools/carrick/commit/e699fc62db200a9d4910aa29e2da35e9f27ec7e0))
* withdraw a model route row inside a handler another file registers ([#4238](https://github.com/carrick-tools/carrick/issues/4238)) ([#4258](https://github.com/carrick-tools/carrick/issues/4258)) ([838a099](https://github.com/carrick-tools/carrick/commit/838a0993ab55e388ad4987670576008c0cc00799))


### Refactoring

* **scanner:** delete the new_url_target rule (C11) ([#3951](https://github.com/carrick-tools/carrick/issues/3951)) ([81038ec](https://github.com/carrick-tools/carrick/commit/81038ec9f35d3379d6e792511bb095fe911476f3))


### Documentation

* **check:** --no-rescan wording matches the probe that never walks ([#4405](https://github.com/carrick-tools/carrick/issues/4405)) ([7f4c844](https://github.com/carrick-tools/carrick/commit/7f4c8445d88618de0c6c9ab2fc95e39431db2312))
* **runner:** type loss holds the stored index; memory deaths re-analysed at the run's cap ([#4147](https://github.com/carrick-tools/carrick/issues/4147), [#4182](https://github.com/carrick-tools/carrick/issues/4182)) ([#4222](https://github.com/carrick-tools/carrick/issues/4222)) ([fcf991c](https://github.com/carrick-tools/carrick/commit/fcf991c3bfe9e95db124deb1fc2a2f35b0ec1e8a))
* **sidecar:** the declared reason is stated by the code or a library it uses (carrick[#3995](https://github.com/carrick-tools/carrick/issues/3995) T7) ([#4243](https://github.com/carrick-tools/carrick/issues/4243)) ([d0c32c9](https://github.com/carrick-tools/carrick/commit/d0c32c98c9c274590ccc36dadc4840d1a1eea0c4))
* the recheck block's engine_ready field ([#3948](https://github.com/carrick-tools/carrick/issues/3948)) ([#4179](https://github.com/carrick-tools/carrick/issues/4179)) ([ac6e4b6](https://github.com/carrick-tools/carrick/commit/ac6e4b6ea08521bf087dcd901117c2565d1b6265))


### CI/CD

* **plugin:** run the package suite in the merge queue ([#4140](https://github.com/carrick-tools/carrick/issues/4140)) ([60b9719](https://github.com/carrick-tools/carrick/commit/60b9719709962cc064064ed4aea03d6f1001c6ba))

## [0.3.155](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.154...carrick-v0.3.155) (2026-11-13)


### Features

* **compiler engine:** a handler slot may take a function or a file path (or_file) ([#3962](https://github.com/carrick-tools/carrick/issues/3962)) ([ea24f61](https://github.com/carrick-tools/carrick/commit/ea24f6179550dfaed6584b02df4f1c12c8958bf0))
* **compiler engine:** a type that reads another service's declaration is unverifiable ([#1047](https://github.com/carrick-tools/carrick/issues/1047) J1-1) ([#3889](https://github.com/carrick-tools/carrick/issues/3889)) ([efe2256](https://github.com/carrick-tools/carrick/commit/efe22564a13c375408af01619fb911e308d533ae))
* **compiler-engine:** verifier accepts protocol graphql on a server make (S2a) ([#4054](https://github.com/carrick-tools/carrick/issues/4054)) ([5aec76b](https://github.com/carrick-tools/carrick/commit/5aec76bfa15a4ef89b509f037552df257d746615))
* **compiler-engine:** verify invoke_client claims ([#3439](https://github.com/carrick-tools/carrick/issues/3439) S) ([#3970](https://github.com/carrick-tools/carrick/issues/3970)) ([b6efc47](https://github.com/carrick-tools/carrick/commit/b6efc4700c5f36badab59f411dfff125547c6d33))
* **compiler-engine:** verify path-less mounts, handle mounts and pass-through scopes (K1a) ([#3930](https://github.com/carrick-tools/carrick/issues/3930)) ([78773c9](https://github.com/carrick-tools/carrick/commit/78773c9d564f570fa1d8babfd29f5f962a98c481))
* **config:** a declared operation row names the carrick.json line that declares it ([#4002](https://github.com/carrick-tools/carrick/issues/4002)) ([665d397](https://github.com/carrick-tools/carrick/commit/665d397d2d98acad003ae2a5616d10dec24c6890))
* **discovery:** a named function a library runner is handed is walked ([#3442](https://github.com/carrick-tools/carrick/issues/3442)) ([#3901](https://github.com/carrick-tools/carrick/issues/3901)) ([fdff807](https://github.com/carrick-tools/carrick/commit/fdff807fe7cb055cdac8226fb2bc3d6863f3d985))
* **fact layer:** the text reader reads this.&lt;field&gt; set from a constructor parameter ([#3678](https://github.com/carrick-tools/carrick/issues/3678) S6-2) ([#4024](https://github.com/carrick-tools/carrick/issues/4024)) ([231300e](https://github.com/carrick-tools/carrick/commit/231300ea398e75a0fbfcec3966526461055143e4))
* **hook:** fact lines for shell writes and Write over a file, from git diff against HEAD ([#4010](https://github.com/carrick-tools/carrick/issues/4010)) ([3ac0557](https://github.com/carrick-tools/carrick/commit/3ac055713eddc334b4014bdea8091c55d7647419))
* **hooks:** a clean late answer for files Stop named is said once ([#3905](https://github.com/carrick-tools/carrick/issues/3905)) ([9e08384](https://github.com/carrick-tools/carrick/commit/9e08384ffea022074f90bbbfff66d7813cec4c5a))
* **hooks:** Grep, Glob and MCP calls carry late re-check answers ([#3908](https://github.com/carrick-tools/carrick/issues/3908)) ([5e65b22](https://github.com/carrick-tools/carrick/commit/5e65b226467d904de5f3becc344d75b09e34ac54))
* **hooks:** record each hook's run time; status shows p50/p90; session start names a slow hook ([#3900](https://github.com/carrick-tools/carrick/issues/3900)) ([6220782](https://github.com/carrick-tools/carrick/commit/6220782fb817b32e2f201677da59418de34ee022))
* **library-store:** ask bare Deno imports mapped to npm: packages ([#4070](https://github.com/carrick-tools/carrick/issues/4070)) ([#4111](https://github.com/carrick-tools/carrick/issues/4111)) ([7a788be](https://github.com/carrick-tools/carrick/commit/7a788be57dd8016ed2c168013ac2148e10baa9dc))
* **library-store:** honour a configured Deno lock path ([#4070](https://github.com/carrick-tools/carrick/issues/4070)) ([#4112](https://github.com/carrick-tools/carrick/issues/4112)) ([f45b94b](https://github.com/carrick-tools/carrick/commit/f45b94bd663c597dc8669260a20e042df44426a2))
* **library:** the library reader reads its name slot through the text reader (B10-3) ([#3853](https://github.com/carrick-tools/carrick/issues/3853)) ([c84b7b2](https://github.com/carrick-tools/carrick/commit/c84b7b279fe1145429c00a7f89e26d148a0c9bc3))
* **npm:** callers, same-name and package fact lines at edit time ([#4016](https://github.com/carrick-tools/carrick/issues/4016)) ([c2bacb1](https://github.com/carrick-tools/carrick/commit/c2bacb11cc60db8a58e11f96083317c32bf67b02))
* **npm:** edit-time fact lines from a local fact file ([#3974](https://github.com/carrick-tools/carrick/issues/3974)) ([3b4dd93](https://github.com/carrick-tools/carrick/commit/3b4dd93e9d9fa8dcc7995fff3fcd730c454eafb0))
* **npm:** fact lines are on by default; CARRICK_FACT_LINES=0 turns them off ([#4132](https://github.com/carrick-tools/carrick/issues/4132)) ([f880b94](https://github.com/carrick-tools/carrick/commit/f880b940540cac4ab38524017c8ea3400e6961c8))
* **npm:** with a fact file, the edit hook prints at once and queues the probe's work (T12-2) ([#4129](https://github.com/carrick-tools/carrick/issues/4129)) ([c70da0a](https://github.com/carrick-tools/carrick/commit/c70da0ae8a3ff245b37ed40fc91b3b23c97de639))
* **possible-calls:** a lead lists every end its call reaches ([#3838](https://github.com/carrick-tools/carrick/issues/3838)) ([c7aedc9](https://github.com/carrick-tools/carrick/commit/c7aedc9e1c1b18682f1b202d0814cf9546bd46cb))
* **request-summary:** a URL builder that only calls a method on its query local is still a builder (C11 T2) ([#3903](https://github.com/carrick-tools/carrick/issues/3903)) ([993986f](https://github.com/carrick-tools/carrick/commit/993986ffdc1ceee1a269871ae2254f5a17d8c6f6))
* **resolve:** a destructured options key with a default is the caller's key, else the default ([#3608](https://github.com/carrick-tools/carrick/issues/3608) T1) ([#3623](https://github.com/carrick-tools/carrick/issues/3623)) ([1c6306e](https://github.com/carrick-tools/carrick/commit/1c6306e110b31cf403fa154c1f13bf12f8ddd950))
* **scanner:** a written let holds, at each read, only the writes that reach it ([#3679](https://github.com/carrick-tools/carrick/issues/3679) S8 T1) ([#4109](https://github.com/carrick-tools/carrick/issues/4109)) ([08b75f1](https://github.com/carrick-tools/carrick/commit/08b75f11a598c87c6ef25143b7d0afcd2fde5036))
* **scanner:** an unserved procedure route is saved with the walk's own reason ([#3929](https://github.com/carrick-tools/carrick/issues/3929)) ([28d3797](https://github.com/carrick-tools/carrick/commit/28d3797af2190b776176d7487c0a8cb4423848ce))
* **scanner:** PR result counts pairs main compared that this run could not ([#4008](https://github.com/carrick-tools/carrick/issues/4008)) ([c6a1624](https://github.com/carrick-tools/carrick/commit/c6a162427f08ce3ecff09ae4f8483a180e4b5d99))
* **scanner:** read a graphql make's mount into Decided::graphql_mounts (S2b-1) ([#4068](https://github.com/carrick-tools/carrick/issues/4068)) ([76e4938](https://github.com/carrick-tools/carrick/commit/76e493857187368dc1fea345926e4005b13615bf))
* **scan:** read path-less mounts, handle mounts and pass-through members (K1b) ([#3955](https://github.com/carrick-tools/carrick/issues/3955)) ([292399d](https://github.com/carrick-tools/carrick/commit/292399d58338d60d44ae3c917d32120859d820a8))
* **scan:** say which local stage a service's analysis is in ([#3906](https://github.com/carrick-tools/carrick/issues/3906)) ([b0e1357](https://github.com/carrick-tools/carrick/commit/b0e1357aedbcece59b22944fb58a62d09a8414f4))
* **sidecar:** every untyped manifest entry says why ([#3995](https://github.com/carrick-tools/carrick/issues/3995) T1) ([#4021](https://github.com/carrick-tools/carrick/issues/4021)) ([38f07bd](https://github.com/carrick-tools/carrick/commit/38f07bdf5eddca34301530dcbdf1cf808a163c26))
* **sidecar:** the compiler engine names why an untyped alias is untyped ([#3995](https://github.com/carrick-tools/carrick/issues/3995) T2) ([#4027](https://github.com/carrick-tools/carrick/issues/4027)) ([53ad13f](https://github.com/carrick-tools/carrick/commit/53ad13f158730b185f694e5830a615a01bd1c096))
* **types:** the compiler engine writes the package alias a receiver is declared as ([#3931](https://github.com/carrick-tools/carrick/issues/3931)) ([b6bc4bd](https://github.com/carrick-tools/carrick/commit/b6bc4bd1ba42b53d0da56ccc45c93aa692ab4b5c))
* **unread-sites:** cap by whole files and name the files it cut ([#3688](https://github.com/carrick-tools/carrick/issues/3688) U7) ([#3960](https://github.com/carrick-tools/carrick/issues/3960)) ([482d82e](https://github.com/carrick-tools/carrick/commit/482d82ef8b7df89e490b78486f84c59b306b2fc8))


### Bug Fixes

* a route the receiver trace writes asks for its response type ([#4097](https://github.com/carrick-tools/carrick/issues/4097)) ([0911780](https://github.com/carrick-tools/carrick/commit/0911780356977d04702c688ce162c04a7df23ab1))
* **boundary:** write the retired literal fields again, and check older releases read every blob ([#3894](https://github.com/carrick-tools/carrick/issues/3894)) ([4c9afbb](https://github.com/carrick-tools/carrick/commit/4c9afbbcdc35e44bcbf12d5bf68f41e98aa67252))
* **ci:** clippy 1.100 needless_bool on main, lint toolchain pinned ([#4032](https://github.com/carrick-tools/carrick/issues/4032)) ([aed38ef](https://github.com/carrick-tools/carrick/commit/aed38ef78cb3c72e3b33d23468a5a666481f004a))
* **cloud-storage:** a sibling blob's unknown reason word is kept, not a failed read ([#3989](https://github.com/carrick-tools/carrick/issues/3989) S0) ([#4033](https://github.com/carrick-tools/carrick/issues/4033)) ([d904950](https://github.com/carrick-tools/carrick/commit/d904950553293cdfb661733eb6a7c9159f1ebf57))
* **compat:** a no-surface pair says why its types were lost and is not judged (LED-2) ([#3997](https://github.com/carrick-tools/carrick/issues/3997)) ([d8935d2](https://github.com/carrick-tools/carrick/commit/d8935d2c9fbc0d40859f5361a16dd9e056f6bf65))
* **compiler engine:** the untrusted read bound admits the Deno npm packages the scan resolved ([#4076](https://github.com/carrick-tools/carrick/issues/4076)) ([#4086](https://github.com/carrick-tools/carrick/issues/4086)) ([2a2c4a7](https://github.com/carrick-tools/carrick/commit/2a2c4a7298de01c88878c5625b7affd892a2dbb0))
* **compiler-engine:** library verification asks a fresh process once when the engine died ([#3933](https://github.com/carrick-tools/carrick/issues/3933)) ([76a3a7a](https://github.com/carrick-tools/carrick/commit/76a3a7ae25466e6494aa90d97e78b67036f427ae))
* **compiler-engine:** load packages a TypeScript file only requires into the rows walk ([#3971](https://github.com/carrick-tools/carrick/issues/3971)) ([#3979](https://github.com/carrick-tools/carrick/issues/3979)) ([c47bd64](https://github.com/carrick-tools/carrick/commit/c47bd643b602662918b9da2caf73b97a77e7f21d))
* **compiler-engine:** the retype abstains when the stated type holds an enclosing type parameter ([#3897](https://github.com/carrick-tools/carrick/issues/3897)) ([#3927](https://github.com/carrick-tools/carrick/issues/3927)) ([5371be2](https://github.com/carrick-tools/carrick/commit/5371be229dab415e0ca31831978de1a3ff32a36c))
* **decided-sites:** an op that runs the function it is handed is a runner on its member ([#3481](https://github.com/carrick-tools/carrick/issues/3481) T5) ([#4055](https://github.com/carrick-tools/carrick/issues/4055)) ([04a9a96](https://github.com/carrick-tools/carrick/commit/04a9a96c34a26dcece148ec1a3d2d512918d7123))
* **derive:** derive a Deno app a workspace glob holds without a package.json ([#3972](https://github.com/carrick-tools/carrick/issues/3972)) ([fc4eed1](https://github.com/carrick-tools/carrick/commit/fc4eed1d183fadb6d298b180e3582ffd9be7a645))
* **discovery:** a client call of a procedure its router lacks stays a call row (S0) ([#3832](https://github.com/carrick-tools/carrick/issues/3832)) ([e7de652](https://github.com/carrick-tools/carrick/commit/e7de652caaddde5372b9a30f4e92f2c10e168203))
* **discovery:** the first answer's discovery reads the receiver trace ([#4077](https://github.com/carrick-tools/carrick/issues/4077)) ([#4101](https://github.com/carrick-tools/carrick/issues/4101)) ([345a5f9](https://github.com/carrick-tools/carrick/commit/345a5f9338bf139ae044078e369ad75f3cf29a07))
* **fact layer:** save a message template's own call when no caller fills its hole ([#3784](https://github.com/carrick-tools/carrick/issues/3784)) ([#3983](https://github.com/carrick-tools/carrick/issues/3983)) ([002eab8](https://github.com/carrick-tools/carrick/commit/002eab80378a268bc4910ba7d8107c23f5b6dfbb))
* **facts:** read a regex inside a template substitution with the main lexer ([#4030](https://github.com/carrick-tools/carrick/issues/4030)) ([f528f37](https://github.com/carrick-tools/carrick/commit/f528f37ee0345d0bec7e8f01a4bac244282df446))
* **findings:** on_main wins over the candidate checks in the break answer ([#3895](https://github.com/carrick-tools/carrick/issues/3895)) ([#3904](https://github.com/carrick-tools/carrick/issues/3904)) ([45fd096](https://github.com/carrick-tools/carrick/commit/45fd0967f7dff86828502f3ce6bdf0ddee409df3))
* **graphql:** a field the PR deletes from a printed schema is a certain break ([#4001](https://github.com/carrick-tools/carrick/issues/4001)) ([f50a60c](https://github.com/carrick-tools/carrick/commit/f50a60c6be0381d2c50f2526153188e0108b99ea))
* **graphql:** a selected field the PR retypes in a printed schema is a certain break ([#4019](https://github.com/carrick-tools/carrick/issues/4019)) ([600e8fe](https://github.com/carrick-tools/carrick/commit/600e8fef486efdb628d85082d2b5b1ec11cef87d))
* **graphql:** a walked schema's served verdict does not depend on service order ([#3663](https://github.com/carrick-tools/carrick/issues/3663)) ([#3888](https://github.com/carrick-tools/carrick/issues/3888)) ([75d6a28](https://github.com/carrick-tools/carrick/commit/75d6a28f26d69c068f7b9368d4130552b4445c1c))
* **graphql:** place a schema producer on its field's name line ([#1295](https://github.com/carrick-tools/carrick/issues/1295)) ([#4000](https://github.com/carrick-tools/carrick/issues/4000)) ([65a8768](https://github.com/carrick-tools/carrick/commit/65a87688da9995e45e7c631466de7826b6013d42))
* **graphql:** place code-first root fields from the service's schema ([#1295](https://github.com/carrick-tools/carrick/issues/1295)) ([#3998](https://github.com/carrick-tools/carrick/issues/3998)) ([1e0fcdf](https://github.com/carrick-tools/carrick/commit/1e0fcdfeda5266db955c8c569dba3af116fb4c26))
* **hook:** an ended sub-agent's late answers reach the main session once ([#4074](https://github.com/carrick-tools/carrick/issues/4074)) ([#4110](https://github.com/carrick-tools/carrick/issues/4110)) ([6d7a31b](https://github.com/carrick-tools/carrick/commit/6d7a31b580cebfd9b56dd0714b6525d1181d8fad))
* **hook:** key the session record on agent_id too, so a sub-agent's edits stay out of the parent's Stop ([#4009](https://github.com/carrick-tools/carrick/issues/4009)) ([80245d0](https://github.com/carrick-tools/carrick/commit/80245d0bc9242de12a1b8be821789ef4e76a72bc)), closes [#3965](https://github.com/carrick-tools/carrick/issues/3965)
* **hook:** print each dispatch case once, with its case, on a Read ([#3957](https://github.com/carrick-tools/carrick/issues/3957)) ([09bf99b](https://github.com/carrick-tools/carrick/commit/09bf99b9272168d8226d3d562ce7803c24b806b0))
* **hooks:** fact lines off unless CARRICK_FACT_LINES=1 ([#4040](https://github.com/carrick-tools/carrick/issues/4040)) ([12deeba](https://github.com/carrick-tools/carrick/commit/12deeba39cc99e1fc0c2b17e6bb55f77bfff4aa9))
* **hooks:** print no unread-call lines in post-edit, late and Stop hooks ([#3932](https://github.com/carrick-tools/carrick/issues/3932)) ([#3976](https://github.com/carrick-tools/carrick/issues/3976)) ([c50401e](https://github.com/carrick-tools/carrick/commit/c50401eb0c40bf12496d8c74a87a21d455d21174))
* **hooks:** Stop never waits; late answers ride the next hook event ([#3902](https://github.com/carrick-tools/carrick/issues/3902)) ([b912c77](https://github.com/carrick-tools/carrick/commit/b912c77f912139e2c78c4c21db98e5139e4d320c))
* **hooks:** the post-edit probe waits at most 600 ms ([#3907](https://github.com/carrick-tools/carrick/issues/3907)) ([3d25628](https://github.com/carrick-tools/carrick/commit/3d2562855a6a2422cc0c4aa8b1f659d2ed485433))
* **hook:** Stop says a clean named whole-change check once ([#4082](https://github.com/carrick-tools/carrick/issues/4082)) ([#4085](https://github.com/carrick-tools/carrick/issues/4085)) ([a29e6c6](https://github.com/carrick-tools/carrick/commit/a29e6c650feb39ceab2d239b28080e09c9b5670f))
* **imported-member:** the name join drops a member the compiler says the call does not reach ([#4120](https://github.com/carrick-tools/carrick/issues/4120)) ([#4125](https://github.com/carrick-tools/carrick/issues/4125)) ([0241d40](https://github.com/carrick-tools/carrick/commit/0241d40fff371934ee802b3a80cef113e6c77946))
* **library store:** unanswered packages are saved, and failures count only what the scan asked ([#4018](https://github.com/carrick-tools/carrick/issues/4018)) ([9cb3360](https://github.com/carrick-tools/carrick/commit/9cb3360ff179ba7c2829b4cf6f264463ed8780da))
* **library-claims:** save library sites with no verdict as unanswered unread sites (DS-V-2) ([#3952](https://github.com/carrick-tools/carrick/issues/3952)) ([7e77e41](https://github.com/carrick-tools/carrick/commit/7e77e41043815838b7f859fe73ab8b8f7af31ad8))
* **library-store:** ask and join Deno npm: specifiers ([#4070](https://github.com/carrick-tools/carrick/issues/4070), [#1722](https://github.com/carrick-tools/carrick/issues/1722)) ([#4098](https://github.com/carrick-tools/carrick/issues/4098)) ([eeef640](https://github.com/carrick-tools/carrick/commit/eeef64000f61556e160bd163938b5577628a0a62))
* **local:** a re-check stopped at its budget is never a clean result ([#3860](https://github.com/carrick-tools/carrick/issues/3860)) ([#3863](https://github.com/carrick-tools/carrick/issues/3863)) ([617a280](https://github.com/carrick-tools/carrick/commit/617a280d4952d926a5347fc7b71257ce4b73fb5b))
* **names:** a message name built over an environment read is an unread site (env_value) ([#3846](https://github.com/carrick-tools/carrick/issues/3846)) ([#3864](https://github.com/carrick-tools/carrick/issues/3864)) ([ca7b213](https://github.com/carrick-tools/carrick/commit/ca7b2138bb48154b825950c5a7c262cc76d436a6))
* one row per operation at a call line (carrick[#3984](https://github.com/carrick-tools/carrick/issues/3984)) ([#4100](https://github.com/carrick-tools/carrick/issues/4100)) ([b10852a](https://github.com/carrick-tools/carrick/commit/b10852a635b2315f2962a7b729695c770a336861))
* **plugin:** the hook manifest registers what carrick init installs ([#4084](https://github.com/carrick-tools/carrick/issues/4084)) ([#4114](https://github.com/carrick-tools/carrick/issues/4114)) ([cc60ba1](https://github.com/carrick-tools/carrick/commit/cc60ba18fb9a60f74fc7ac6f48e8babd2700e6e6))
* **request-summary:** a URL local of an unstated base and a parameter keeps its pieces ([#3780](https://github.com/carrick-tools/carrick/issues/3780)) ([fb11729](https://github.com/carrick-tools/carrick/commit/fb11729a1f70ff35077bd7147349ef6a08bf64d8))
* **request-summary:** keep wrapper callers' sites beside a summary row (C11 T1) ([#3918](https://github.com/carrick-tools/carrick/issues/3918)) ([b7d1eed](https://github.com/carrick-tools/carrick/commit/b7d1eeda8889984e2649ed9b3878a0ee9b6a5b37))
* **request-summary:** state a wrapper's open request once, at its callers ([#3961](https://github.com/carrick-tools/carrick/issues/3961)) ([#4003](https://github.com/carrick-tools/carrick/issues/4003)) ([f6b0daf](https://github.com/carrick-tools/carrick/commit/f6b0dafc6dc05af799ea0340b53b6fdb70502462))
* **scanner:** a callback parameter in a runner-run function stops as runs_by_library ([#3481](https://github.com/carrick-tools/carrick/issues/3481)) ([#4057](https://github.com/carrick-tools/carrick/issues/4057)) ([9b2f9bf](https://github.com/carrick-tools/carrick/commit/9b2f9bffa03984c276825d977fdb528aad4900c0))
* **scanner:** a client procedure call whose router type does not resolve is saved unread ([#3847](https://github.com/carrick-tools/carrick/issues/3847)) ([#3975](https://github.com/carrick-tools/carrick/issues/3975)) ([e878c31](https://github.com/carrick-tools/carrick/commit/e878c311c349809edbbaeb66df4804d4b9950815))
* **scanner:** a decorator route with an array of paths states one route per literal ([#3977](https://github.com/carrick-tools/carrick/issues/3977)) ([515bb33](https://github.com/carrick-tools/carrick/commit/515bb33ed4c7c273809fc9fae7d54cda27583308))
* **scanner:** a runner's slot is read through the argument's value ([#3481](https://github.com/carrick-tools/carrick/issues/3481) T1) ([#4058](https://github.com/carrick-tools/carrick/issues/4058)) ([685edc2](https://github.com/carrick-tools/carrick/commit/685edc26cedc0593b37f67220a9577d8e1bb537b))
* **scanner:** a subscription states no method unless its label does ([#4048](https://github.com/carrick-tools/carrick/issues/4048)) ([#4075](https://github.com/carrick-tools/carrick/issues/4075)) ([4d42636](https://github.com/carrick-tools/carrick/commit/4d42636844bd8db6e0b88dec06eb8e385dfe55d4))
* **scanner:** save a wrapper's callers when its URL runs through an unread helper ([#4026](https://github.com/carrick-tools/carrick/issues/4026)) ([718b575](https://github.com/carrick-tools/carrick/commit/718b5757e62ac7fd4121e024103f128a3992c288))
* **scanner:** server procedure sites state their method through procedure_wire_label ([#4064](https://github.com/carrick-tools/carrick/issues/4064)) ([56557bb](https://github.com/carrick-tools/carrick/commit/56557bbd93f964faf46aeaccf0cb532a63313c31))
* **scanner:** tag routes registered in test-helper files as mock ([#3973](https://github.com/carrick-tools/carrick/issues/3973)) ([f292663](https://github.com/carrick-tools/carrick/commit/f292663618d9b9ef68c938d756ad7f3fe2562161))
* **scanner:** x.toString() over a choice reads as the choice (C11 T3b) ([#3987](https://github.com/carrick-tools/carrick/issues/3987)) ([fbdf579](https://github.com/carrick-tools/carrick/commit/fbdf5790f4d23a8e74775ae7782338a2d66f7be0))
* **sidecar:** a line-only route row reads the labelled sends of a handler that returns nothing ([#4103](https://github.com/carrick-tools/carrick/issues/4103)) ([b5258b9](https://github.com/carrick-tools/carrick/commit/b5258b9d36fe08c5668d618bcf684620e8e1fe49))
* **sidecar:** a located bare any/unknown says declared, not not_recorded ([#4046](https://github.com/carrick-tools/carrick/issues/4046)) ([#4072](https://github.com/carrick-tools/carrick/issues/4072)) ([45996cd](https://github.com/carrick-tools/carrick/commit/45996cd8093faa19758c703246cab9f590373589))
* **sidecar:** package tools the scan spawns get only the environment they need ([#4116](https://github.com/carrick-tools/carrick/issues/4116)) ([44c9b35](https://github.com/carrick-tools/carrick/commit/44c9b356be4100db1fd13d2e7894a0400774b461))
* **unread sites:** save a sibling-helper route registration as an HTTP route (T3a) ([#4015](https://github.com/carrick-tools/carrick/issues/4015)) ([e8e22dc](https://github.com/carrick-tools/carrick/commit/e8e22dc5f3a63a2d7da78452adf622ad7fda670d))
* **unread-sites:** the cap lists operation rows first ([#4029](https://github.com/carrick-tools/carrick/issues/4029)) ([75707f1](https://github.com/carrick-tools/carrick/commit/75707f1ab236ef82d56ad23c6e29de7e56a28233))
* **unread:** a failed implementations ask marks its interface_member sites unanswered ([#3999](https://github.com/carrick-tools/carrick/issues/3999)) ([9f68494](https://github.com/carrick-tools/carrick/commit/9f6849441407e172459ef28de6f7a8ccb49d3205))


### Refactoring

* **sidecar:** one node locator and one machinery test for the compiler engine's infer and capture ([#3500](https://github.com/carrick-tools/carrick/issues/3500)) ([#3813](https://github.com/carrick-tools/carrick/issues/3813)) ([757189f](https://github.com/carrick-tools/carrick/commit/757189f9df4c033285946d15a84e775394d246d8))
* **socket:** delete the socket.io package-name rules from the socket pass (C06 D3) ([#3854](https://github.com/carrick-tools/carrick/issues/3854)) ([25d37bc](https://github.com/carrick-tools/carrick/commit/25d37bcfd54bfd688cdc4913344984df8fe0d592))


### Performance

* **check:** time the check parent and keep judge answers per index and build ([#3868](https://github.com/carrick-tools/carrick/issues/3868)) ([b1e71fc](https://github.com/carrick-tools/carrick/commit/b1e71fc88aa325a771071fb945f5be76ca4a9a25))
* **engine:** build a service's site records once ([#3866](https://github.com/carrick-tools/carrick/issues/3866)) ([feba486](https://github.com/carrick-tools/carrick/commit/feba486634f0fb8652ba76aec126a230eb977ad8))
* **engine:** send the library-store ask before the implementations ask, and start each service's compiler engine before its discovery ([#3869](https://github.com/carrick-tools/carrick/issues/3869)) ([3b7b508](https://github.com/carrick-tools/carrick/commit/3b7b508bb6c25ea080a765e5c3f26ebb1bf4b52c))
* **hook:** a session write prunes the sessions folder at most once an hour ([#4038](https://github.com/carrick-tools/carrick/issues/4038)) ([2d4a1b8](https://github.com/carrick-tools/carrick/commit/2d4a1b8b909f53efd5adcf78c782874e3dc8cb25))
* **hook:** late delivery reads only what may still be owed ([#4037](https://github.com/carrick-tools/carrick/issues/4037)) ([2bf80a8](https://github.com/carrick-tools/carrick/commit/2bf80a8403e3f623aabf8679024a075635ef4b89))
* **match:** split each path once in the pairing pool ([#3875](https://github.com/carrick-tools/carrick/issues/3875)) ([2ed4a8c](https://github.com/carrick-tools/carrick/commit/2ed4a8c6d705a65c51fe7a08f98c088975056c52))


### Documentation

* client semantics names command-object sends ([#3473](https://github.com/carrick-tools/carrick/issues/3473)) ([dcd7bd1](https://github.com/carrick-tools/carrick/commit/dcd7bd13741e05daab93ed2dc177f77ec884c33c))
* **hook:** name the plan in stop-wait's reference by what it covers ([#3964](https://github.com/carrick-tools/carrick/issues/3964)) ([00c0779](https://github.com/carrick-tools/carrick/commit/00c07797faf00e6669b788065bd49268a772a567))
* local-mode output lists the hosted sync record ([#3469](https://github.com/carrick-tools/carrick/issues/3469)) ([14bbbc5](https://github.com/carrick-tools/carrick/commit/14bbbc50f3b8586092397c4b8bc289cf2a317c5a))
* no hook waits for a running re-check ([#3926](https://github.com/carrick-tools/carrick/issues/3926)) ([2e8b8de](https://github.com/carrick-tools/carrick/commit/2e8b8debf6669848ab93e1f58b32cc48eda526e0))
* the generated operations marker and older-scanner behaviour (C16 T2) ([#3812](https://github.com/carrick-tools/carrick/issues/3812)) ([285fa6c](https://github.com/carrick-tools/carrick/commit/285fa6cc6077da43e92cafd07ab9e32422cb666b))
* the lister's receiver properties in the sidecar protocol ([#3706](https://github.com/carrick-tools/carrick/issues/3706)) ([e2f6164](https://github.com/carrick-tools/carrick/commit/e2f6164eefea49f39dabe38c08c3f568e9be13cf))
* the local boundary note and status no longer carry a route-literal count ([#3761](https://github.com/carrick-tools/carrick/issues/3761)) ([a15238d](https://github.com/carrick-tools/carrick/commit/a15238debffaa1ee44695357cfe805f577da3f70))
* the recheck block's new_functions[].lead field ([#3717](https://github.com/carrick-tools/carrick/issues/3717)) ([dcc323c](https://github.com/carrick-tools/carrick/commit/dcc323c5617df81d4e578b9c5086464dc6de6d60))
* what the hooks deliver, with no reuse nudge ([#3464](https://github.com/carrick-tools/carrick/issues/3464)) ([4281298](https://github.com/carrick-tools/carrick/commit/4281298a3965d540c3dc4ad8a691dd5fc8391ae7))


### CI/CD

* **release:** cut from the release pointer branch; release-please only writes the version PR ([#4043](https://github.com/carrick-tools/carrick/issues/4043)) ([54f9c98](https://github.com/carrick-tools/carrick/commit/54f9c98a3ca7839a33fc2b4bd0de5a2bf4413c85))
* **release:** release-cut-check.py, the one gate every cut reads ([#4042](https://github.com/carrick-tools/carrick/issues/4042)) ([338df4c](https://github.com/carrick-tools/carrick/commit/338df4c52cba90510702d06bcc9d9b8413495c1f))

## [0.3.154](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.153...carrick-v0.3.154) (2026-11-11)


### Features

* **check:** an added test that moves no test-only file is answered from the index ([#3765](https://github.com/carrick-tools/carrick/issues/3765)) ([ab65184](https://github.com/carrick-tools/carrick/commit/ab65184d2fdb6237aa24d75fb8be6be2841fc5a3))
* **check:** an edit no service reads is answered from the index ([#3759](https://github.com/carrick-tools/carrick/issues/3759)) ([65d45cc](https://github.com/carrick-tools/carrick/commit/65d45ccff7d7fc9b9dbfcd3f8edf85a7c642a186))
* **check:** record each judged pair's outcome and reason kind in the run log ([#3733](https://github.com/carrick-tools/carrick/issues/3733)) ([3feaee6](https://github.com/carrick-tools/carrick/commit/3feaee6979abc3d0ce45bfe473c6e23b9acbf237))
* **config:** a generated operations block writes candidate rows ([#3820](https://github.com/carrick-tools/carrick/issues/3820)) ([0777faa](https://github.com/carrick-tools/carrick/commit/0777faa60ac848b8f168a818c9345213071bd632))
* discovery logs the file a slow per-file step is on ([#3770](https://github.com/carrick-tools/carrick/issues/3770)) ([fb85928](https://github.com/carrick-tools/carrick/commit/fb85928478203ed2e1ce7a83e204fd574c75a98f))
* **findings:** break on the wire, edge source on stored sites (B1) ([#3734](https://github.com/carrick-tools/carrick/issues/3734)) ([ff40391](https://github.com/carrick-tools/carrick/commit/ff40391814d4bced79f4bc913bc03b7a519da316))
* **match:** a call that names a procedure pairs by its router and key path ([#3755](https://github.com/carrick-tools/carrick/issues/3755)) ([156a9bb](https://github.com/carrick-tools/carrick/commit/156a9bbb0d39a0a8488fd53ef6f9027f7ef13e94))
* **resolve:** a parameter table and each call's arguments as text (B10-1a) ([#3796](https://github.com/carrick-tools/carrick/issues/3796)) ([faae020](https://github.com/carrick-tools/carrick/commit/faae0200743f77adf14a52ac3115fa2a034c1c92))
* **resolve:** read a name through callers as pieces, cap per caller chain, and a dry-run census (B10-2a2) ([#3844](https://github.com/carrick-tools/carrick/issues/3844)) ([ca85ee8](https://github.com/carrick-tools/carrick/commit/ca85ee83b929ee5daf42b949bc0788fc2251bb53))
* **resolve:** spans on text terms, the summaries' pieces per argument part, and the detached-member parameter key (B10-2a1) ([#3831](https://github.com/carrick-tools/carrick/issues/3831)) ([ec0853d](https://github.com/carrick-tools/carrick/commit/ec0853d939754912ee14cb62dc264ebec610765e))
* **resolve:** the text reader reads a parameter through its callers, on request (B10-1b) ([#3801](https://github.com/carrick-tools/carrick/issues/3801)) ([096fa39](https://github.com/carrick-tools/carrick/commit/096fa39cbd4ad28776bfafd9a7b309fbf1c07820))
* **resolve:** the value resolver says why it read nothing ([#3688](https://github.com/carrick-tools/carrick/issues/3688) U2) ([#3723](https://github.com/carrick-tools/carrick/issues/3723)) ([4107a86](https://github.com/carrick-tools/carrick/commit/4107a86a1957c80bcbf2c95d2c5711d17b37f403))
* **scanner:** a client procedure call states its router and key path ([#3763](https://github.com/carrick-tools/carrick/issues/3763)) ([6b6236f](https://github.com/carrick-tools/carrick/commit/6b6236fe528a4bfd42cd4636174b7d25aa822664))
* **scanner:** a method decorated through an in-repo decorator factory saves a stop at the method ([#3688](https://github.com/carrick-tools/carrick/issues/3688) C1) ([#3851](https://github.com/carrick-tools/carrick/issues/3851)) ([29506f7](https://github.com/carrick-tools/carrick/commit/29506f7082854f37c4102c4c14cb4121e90e8b4f))
* **scanner:** a wrapper caller the send side could not compose is an unread site ([#3688](https://github.com/carrick-tools/carrick/issues/3688) F) ([#3826](https://github.com/carrick-tools/carrick/issues/3826)) ([a23821b](https://github.com/carrick-tools/carrick/commit/a23821b4207d879639e9d374d4f62b482652f44f))
* **scanner:** block-scoped and nested-function locals enter the binding table, read by no one yet ([#3794](https://github.com/carrick-tools/carrick/issues/3794) T1) ([#3827](https://github.com/carrick-tools/carrick/issues/3827)) ([1112578](https://github.com/carrick-tools/carrick/commit/11125782807444789fdf147ef939882bf5308faa))
* **scanner:** count how each reader names a message site (B10-0) ([#3790](https://github.com/carrick-tools/carrick/issues/3790)) ([45364bc](https://github.com/carrick-tools/carrick/commit/45364bc1af998ad98574954d25fb5f3ee610bf21))
* **scanner:** one producer writes unread_sites on the blob ([#3688](https://github.com/carrick-tools/carrick/issues/3688) U3) ([#3721](https://github.com/carrick-tools/carrick/issues/3721)) ([45e6ae4](https://github.com/carrick-tools/carrick/commit/45e6ae408ee5b6842f7dcc7dc69687228266fe04))
* **scanner:** procedure rows state their router and key path ([#3757](https://github.com/carrick-tools/carrick/issues/3757)) ([219c88f](https://github.com/carrick-tools/carrick/commit/219c88f31bdced7d9111a2d9dcb26d09a042c097))
* **scanner:** save calls into packages the scan ended without as unread ([#3684](https://github.com/carrick-tools/carrick/issues/3684)) ([#3752](https://github.com/carrick-tools/carrick/issues/3752)) ([ea8ac9a](https://github.com/carrick-tools/carrick/commit/ea8ac9a03c1ed07b755b565f287c315c09cdc06b))
* **scanner:** the boundary stops writing the route-literal count ([#3762](https://github.com/carrick-tools/carrick/issues/3762)) ([e2088fa](https://github.com/carrick-tools/carrick/commit/e2088faad6f9e2092ad6e625f6d9407d28c55d80))
* **scanner:** the CLI, check and the post-edit hook show the unread sites ([#3688](https://github.com/carrick-tools/carrick/issues/3688) U4) ([#3787](https://github.com/carrick-tools/carrick/issues/3787)) ([dbb0534](https://github.com/carrick-tools/carrick/commit/dbb0534935a5c38c5c6a93e9a035936a20573626))


### Bug Fixes

* a wrapper's new URL(param, base) is read at the caller ([#3786](https://github.com/carrick-tools/carrick/issues/3786)) ([87e483e](https://github.com/carrick-tools/carrick/commit/87e483e3f6ed3ce2616fceeec64a80bc6ad66ffa))
* **boundary:** leave tRPC procedure calls out of unknown_call_paths and calls_without_expected_type ([#3809](https://github.com/carrick-tools/carrick/issues/3809)) ([#3817](https://github.com/carrick-tools/carrick/issues/3817)) ([150fc23](https://github.com/carrick-tools/carrick/commit/150fc238de44fbb9f5bf865296790a969eccb1e9))
* **census:** the dry run reads the argument the site path reads; differs line names term and values (B10-2a2) ([#3858](https://github.com/carrick-tools/carrick/issues/3858)) ([b097cb0](https://github.com/carrick-tools/carrick/commit/b097cb000f1f944aa16f8c10ed1212dfdfd98821))
* **check:** check --changed passes the stated edge source to the shared break answer (B0b) ([#3737](https://github.com/carrick-tools/carrick/issues/3737)) ([6d925b6](https://github.com/carrick-tools/carrick/commit/6d925b6d8429cb812f623dd38093a1abeae64656))
* **ci:** auto-release readies and enqueues with the release token ([#3777](https://github.com/carrick-tools/carrick/issues/3777)) ([6de2e72](https://github.com/carrick-tools/carrick/commit/6de2e72546dba018187200496e308b632e91f5dd))
* **engine:** the run log times the implementations ask as its own phase ([#3861](https://github.com/carrick-tools/carrick/issues/3861)) ([#3865](https://github.com/carrick-tools/carrick/issues/3865)) ([23535ee](https://github.com/carrick-tools/carrick/commit/23535eeac8aec60c4d7f1656fdef471d375e4165))
* **npm:** lockfile platform packages match package.json ([#3783](https://github.com/carrick-tools/carrick/issues/3783)) ([57932db](https://github.com/carrick-tools/carrick/commit/57932db206bb5f4039bb8488833bbfdc15dd8814))
* **output:** the result block names the files the scan could not read and never says every call matches while one is unread ([#3748](https://github.com/carrick-tools/carrick/issues/3748)) ([#3769](https://github.com/carrick-tools/carrick/issues/3769)) ([0b79360](https://github.com/carrick-tools/carrick/commit/0b7936002af1909d57ac25abbd09516e4d5652b3))
* **pr:** a file the scan could not read lists none of its functions as changed ([#3747](https://github.com/carrick-tools/carrick/issues/3747)) ([#3764](https://github.com/carrick-tools/carrick/issues/3764)) ([7eb3a94](https://github.com/carrick-tools/carrick/commit/7eb3a94a5f3223e019f8436bc46f191efd5c33b9))
* **request_summary:** a listener's class is read from the receiver_type rows, not from names ([#3756](https://github.com/carrick-tools/carrick/issues/3756)) ([a197d67](https://github.com/carrick-tools/carrick/commit/a197d67a830b4fcdff71ec6d2d36698cde429bd8))
* **resolve:** a parameter the reader does not read through callers stops as parameter_unread ([#3795](https://github.com/carrick-tools/carrick/issues/3795)) ([#3804](https://github.com/carrick-tools/carrick/issues/3804)) ([f2b2206](https://github.com/carrick-tools/carrick/commit/f2b220609658dfaa075a0d614e5da8639673daa1))
* **scanner:** a .graphql file that does not parse is on the unread list ([#3772](https://github.com/carrick-tools/carrick/issues/3772)) ([39c6909](https://github.com/carrick-tools/carrick/commit/39c69096e2b484141f604fa6d6888ede24e63e60))
* **scanner:** a file main edited after its index is not listed by place ([#3697](https://github.com/carrick-tools/carrick/issues/3697) T2) ([#3732](https://github.com/carrick-tools/carrick/issues/3732)) ([0e9d466](https://github.com/carrick-tools/carrick/commit/0e9d466fd902d81ce54e53f51d78519f6b58270e))
* **scanner:** discovery walks each callback once ([#3775](https://github.com/carrick-tools/carrick/issues/3775)) ([d1e3cd7](https://github.com/carrick-tools/carrick/commit/d1e3cd73900304c97424ca2edf3ba3958b8f8f17))
* **scanner:** every failed library ask sets boundary.library_ask_failed ([#3792](https://github.com/carrick-tools/carrick/issues/3792)) ([#3793](https://github.com/carrick-tools/carrick/issues/3793)) ([13e99dd](https://github.com/carrick-tools/carrick/commit/13e99ddab86b84566bb7863c54a047ee648172d2))
* **scanner:** leave Yarn's own folder out of every walk ([#3746](https://github.com/carrick-tools/carrick/issues/3746)) ([5deaa30](https://github.com/carrick-tools/carrick/commit/5deaa305f109f53375cb17cd39135dcaee87d3a7))
* **scanner:** minimal boolean at the untracked-entry gate (clippy nonminimal_bool) ([#3785](https://github.com/carrick-tools/carrick/issues/3785)) ([84f5460](https://github.com/carrick-tools/carrick/commit/84f54606b23c76707f8ef537bbdd13c5a985fa9f))
* **scanner:** request summaries read return_flow for whether a function hands back its body ([#3823](https://github.com/carrick-tools/carrick/issues/3823)) ([#3850](https://github.com/carrick-tools/carrick/issues/3850)) ([18de52d](https://github.com/carrick-tools/carrick/commit/18de52dc1b99c9281496ccb8b750841c643ba9ff))
* **scan:** NestJS URI versioning is part of a decorator route's path ([#3422](https://github.com/carrick-tools/carrick/issues/3422)) ([#3431](https://github.com/carrick-tools/carrick/issues/3431)) ([6104a58](https://github.com/carrick-tools/carrick/commit/6104a5814362fb37c3dab0d44aea284ce9df78c6))
* **sidecar:** a name slot typed by a defaulted type parameter reads its default (T2b) ([#3753](https://github.com/carrick-tools/carrick/issues/3753)) ([42bcaba](https://github.com/carrick-tools/carrick/commit/42bcabad11a0465df00f3a43902639d16767a0f5))
* **sidecar:** a one-argument result envelope read only for its status states no response ([#3741](https://github.com/carrick-tools/carrick/issues/3741)) ([#3749](https://github.com/carrick-tools/carrick/issues/3749)) ([7d57584](https://github.com/carrick-tools/carrick/commit/7d57584999e91b11cd4e93bea37c7a0879cd5dda))
* **sidecar:** library members keep their real declaration lines ([#3509](https://github.com/carrick-tools/carrick/issues/3509)) ([#3730](https://github.com/carrick-tools/carrick/issues/3730)) ([751db33](https://github.com/carrick-tools/carrick/commit/751db3395adde36ce3cba248a88c91e7d95a0666))
* **sidecar:** list the keys of options intersected with a deferred conditional ([#3736](https://github.com/carrick-tools/carrick/issues/3736)) ([5495ee3](https://github.com/carrick-tools/carrick/commit/5495ee38daa806985ff3de92a22b633d348b6a0f))
* **sidecar:** the lister lists a print that would expand without bound as not printed ([#3750](https://github.com/carrick-tools/carrick/issues/3750)) ([b332148](https://github.com/carrick-tools/carrick/commit/b3321480f2c6bc863b2ec2f13a65d961c36f210d))
* **site-rows:** an old-path site row no longer folds a disagreeing wrapper caller ([#3822](https://github.com/carrick-tools/carrick/issues/3822)) ([#3834](https://github.com/carrick-tools/carrick/issues/3834)) ([64395c6](https://github.com/carrick-tools/carrick/commit/64395c65c6633d3293bd0f46881488f7a1bc8a11))
* **sockets:** a bus op yields to a socket row by call span, not line (C06 D1) ([#3840](https://github.com/carrick-tools/carrick/issues/3840)) ([869b637](https://github.com/carrick-tools/carrick/commit/869b6378a459666534dbf09b7da5a9b7610f368d))
* **socket:** the fact layer drops a reserved connect and an env-named emit (C06 R-D3b) ([#3845](https://github.com/carrick-tools/carrick/issues/3845)) ([3b86e8e](https://github.com/carrick-tools/carrick/commit/3b86e8e7821e3217acfd2623d28b4ef5b8d302b0))
* **types:** a stated global socket row gets its type-manifest entry without the socket pass (D2) ([#3839](https://github.com/carrick-tools/carrick/issues/3839)) ([09f85f0](https://github.com/carrick-tools/carrick/commit/09f85f047a2f7de0c3b36beefcd5c02f7449870c))
* **types:** an annotated const does not type a call inside a function in its initializer ([#3857](https://github.com/carrick-tools/carrick/issues/3857)) ([a8fb7d2](https://github.com/carrick-tools/carrick/commit/a8fb7d2be018b283bf5beece044c1c7fadccc275))


### Refactoring

* **scanner:** one lister and one fork point for what a PR changed ([#3697](https://github.com/carrick-tools/carrick/issues/3697) T3, T5) ([#3729](https://github.com/carrick-tools/carrick/issues/3729)) ([d17d16d](https://github.com/carrick-tools/carrick/commit/d17d16df148e09c55698256103cf4d3399680a25))
* **scanner:** procedures read routers through the binding table ([#3538](https://github.com/carrick-tools/carrick/issues/3538) B10-4a) ([#3797](https://github.com/carrick-tools/carrick/issues/3797)) ([67d1c6b](https://github.com/carrick-tools/carrick/commit/67d1c6bd1624d79850fecd8d78bbf1315f89dff3))


### Documentation

* a re-check stopped at its budget is not checked (carrick[#3860](https://github.com/carrick-tools/carrick/issues/3860)) ([#3867](https://github.com/carrick-tools/carrick/issues/3867)) ([c8c654a](https://github.com/carrick-tools/carrick/commit/c8c654a7ecb2cacd2216cec5d6af2705db3da889))


### CI/CD

* **npm:** refresh lockfile platform entries after each publish; gate main on the lock test ([#3789](https://github.com/carrick-tools/carrick/issues/3789)) ([#3791](https://github.com/carrick-tools/carrick/issues/3791)) ([544de35](https://github.com/carrick-tools/carrick/commit/544de35eafa24d1d3aba8f20d3ce02e33f56b2db))

## [0.3.153](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.152...carrick-v0.3.153) (2026-11-10)


### Features

* **call-graph:** write the in-repo definitions discovery's walk entered ([#3714](https://github.com/carrick-tools/carrick/issues/3714)) ([a055773](https://github.com/carrick-tools/carrick/commit/a055773088865c19b99289c82eb5d9e7c751b350))
* **findings:** one break answer, Finding::break_status ([#3731](https://github.com/carrick-tools/carrick/issues/3731)) ([be95c8f](https://github.com/carrick-tools/carrick/commit/be95c8f1bf03c62b5f6f711bf55a55314ee82b78))
* **npm:** post-edit speaks only with a finding (T4) ([#3687](https://github.com/carrick-tools/carrick/issues/3687)) ([3041924](https://github.com/carrick-tools/carrick/commit/3041924adc50c801f569e28eef0720cd12bc5b43))
* **npm:** the post-edit hook names the indexed function a new one looks like ([#3249](https://github.com/carrick-tools/carrick/issues/3249) T-B) ([#3720](https://github.com/carrick-tools/carrick/issues/3720)) ([245823f](https://github.com/carrick-tools/carrick/commit/245823fe51acf962d48517ce8c84855f0151763e))


### Bug Fixes

* **sidecar:** the position rows read an unbuilt workspace package from its source ([#1910](https://github.com/carrick-tools/carrick/issues/1910)) ([#3699](https://github.com/carrick-tools/carrick/issues/3699)) ([95011c4](https://github.com/carrick-tools/carrick/commit/95011c43d6e9efef730c6d53d10a30ec1ba04894))


### Refactoring

* delete the config-object request candidate gate (blueprint row N22) ([#3704](https://github.com/carrick-tools/carrick/issues/3704)) ([997880c](https://github.com/carrick-tools/carrick/commit/997880c1d0863c203d678b6bf20a4647d027b787))
* delete the fact-file off arms (blueprint row SW4) ([#3707](https://github.com/carrick-tools/carrick/issues/3707)) ([338929e](https://github.com/carrick-tools/carrick/commit/338929e2f859d8f26b33343968fadecd93aad88c))
* delete the messaging-import constructor anchor (blueprint row N20) ([#3703](https://github.com/carrick-tools/carrick/issues/3703)) ([85b4bf4](https://github.com/carrick-tools/carrick/commit/85b4bf48f3e608b28f5ab8ba3f45febec7342194))
* **scanner:** one Stop enum replaces the stop vocabularies ([#3688](https://github.com/carrick-tools/carrick/issues/3688) U1) ([#3715](https://github.com/carrick-tools/carrick/issues/3715)) ([ad3e400](https://github.com/carrick-tools/carrick/commit/ad3e40092c79e14c229f8a290a45bf5bf2fdffbb))

## [0.3.152](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.151...carrick-v0.3.152) (2026-11-09)


### Features

* a class field holds its initialiser and every value written to it (S4c) ([#3637](https://github.com/carrick-tools/carrick/issues/3637)) ([feb15f6](https://github.com/carrick-tools/carrick/commit/feb15f640d72093ae664d9557c24ee86e54f45b8))
* **guards:** a binding written as `new URL(req.url, base)` reads in a dispatch guard (S7b-2) ([#3651](https://github.com/carrick-tools/carrick/issues/3651)) ([bdd7761](https://github.com/carrick-tools/carrick/commit/bdd776129d0ce6994514607d72356cf8388caf59))
* **guards:** a compared binding reads every value written to it (S7b-1) ([#3635](https://github.com/carrick-tools/carrick/issues/3635)) ([207fade](https://github.com/carrick-tools/carrick/commit/207fade13a8222c832c2ee0555c868a4bd684443))
* **guards:** a compared constant reads through the text reader (S7c) ([#3652](https://github.com/carrick-tools/carrick/issues/3652)) ([e279832](https://github.com/carrick-tools/carrick/commit/e279832f4499a9570e2253d2dd5d70f6095a38be)), closes [#3504](https://github.com/carrick-tools/carrick/issues/3504)
* **local:** the probe names the indexed function a new one looks like ([#3716](https://github.com/carrick-tools/carrick/issues/3716)) ([08badb6](https://github.com/carrick-tools/carrick/commit/08badb63c4724194a88e94d9ada128f7b6950561))
* **npm:** a Bash read of a TS file gets the post-read callers line ([#3698](https://github.com/carrick-tools/carrick/issues/3698)) ([166b1b2](https://github.com/carrick-tools/carrick/commit/166b1b2087146604e3a2768eb6ebb5c63885280a))
* **npm:** a Bash write of a TS file goes through the post-edit flow ([#3700](https://github.com/carrick-tools/carrick/issues/3700)) ([7307850](https://github.com/carrick-tools/carrick/commit/7307850e9fa51d90d7613f9a46b0be187ab956fd))
* **npm:** a grep for an indexed function names the sites it did not print ([#3701](https://github.com/carrick-tools/carrick/issues/3701)) ([1315a61](https://github.com/carrick-tools/carrick/commit/1315a611c2f93ae7ce94e2660ba976ef49c72825))
* **npm:** late check --changed answers speak only with a problem (hook audit T3) ([#3686](https://github.com/carrick-tools/carrick/issues/3686)) ([da917f5](https://github.com/carrick-tools/carrick/commit/da917f57f13b6f98830248be045972f414e364bc))
* **npm:** Stop speaks only with a finding or a named clean result, once per set ([#3685](https://github.com/carrick-tools/carrick/issues/3685)) ([67b8f78](https://github.com/carrick-tools/carrick/commit/67b8f784d054e1f442f70a2b724faa1a36f2b2a1))
* **resolver:** an alias of an object entry is that entry's value (S4b-2) ([#3649](https://github.com/carrick-tools/carrick/issues/3649)) ([fd30eda](https://github.com/carrick-tools/carrick/commit/fd30edad84d098afac550a82dcd473298d7a5a19))
* **resolve:** read a key of a factory call or a cached module binding ([#3670](https://github.com/carrick-tools/carrick/issues/3670)) ([#3710](https://github.com/carrick-tools/carrick/issues/3710)) ([352add0](https://github.com/carrick-tools/carrick/commit/352add0ba628719a32c006240bc827e1d6ca0072))
* **sidecar:** list an instance receiver's procedure properties ([#3696](https://github.com/carrick-tools/carrick/issues/3696)) ([#3705](https://github.com/carrick-tools/carrick/issues/3705)) ([650503e](https://github.com/carrick-tools/carrick/commit/650503edb4957e2b858dd84ac05d1ab278650238))


### Bug Fixes

* a removal in a file this scan could not read is named, not listed ([#3660](https://github.com/carrick-tools/carrick/issues/3660)) ([25df360](https://github.com/carrick-tools/carrick/commit/25df36057f737a4bb0298dac676a21f3ca1b59ea))
* **graphql:** a service's GraphQL walk leaves its nested services' directories out ([#3668](https://github.com/carrick-tools/carrick/issues/3668)) ([1e7b2d3](https://github.com/carrick-tools/carrick/commit/1e7b2d3ce66964a9766b796569ad80364cf8c365))
* **npm:** hooks no longer say run carrick init when this carrick is newer than the files ([#3661](https://github.com/carrick-tools/carrick/issues/3661)) ([767b1e0](https://github.com/carrick-tools/carrick/commit/767b1e0b30ab5a71a3e0a119846213b9005047db))
* **orchestrator:** a late-summary row states its base ([#3666](https://github.com/carrick-tools/carrick/issues/3666)) ([c2d57d8](https://github.com/carrick-tools/carrick/commit/c2d57d8aae9f233fc16e1cfb7f6972938106f98d))
* **pr-delta:** name the files whose operation changes the delta cannot list ([#3233](https://github.com/carrick-tools/carrick/issues/3233)) ([#3617](https://github.com/carrick-tools/carrick/issues/3617)) ([080b85c](https://github.com/carrick-tools/carrick/commit/080b85c99ff88db1ea5e4a26e254114e1980e349))
* **request-summary:** a caller-placed row keeps its route when its URL reads a value off a construction or a base built by a call ([#3669](https://github.com/carrick-tools/carrick/issues/3669)) ([423fd37](https://github.com/carrick-tools/carrick/commit/423fd3723f65639fdae74ffac1105cd1c6a736a8))
* **request-summary:** a class field initialiser that is not a function is a body the readers read ([#3667](https://github.com/carrick-tools/carrick/issues/3667)) ([b626b78](https://github.com/carrick-tools/carrick/commit/b626b78b223e305a56b0dbecec8c9e4b5c9dade4))
* **resolve:** a && b lowers to its right side ([#3665](https://github.com/carrick-tools/carrick/issues/3665)) ([6470d05](https://github.com/carrick-tools/carrick/commit/6470d0592e233e04b3890fd7e7c34e31c57aabe0))
* **resolve:** a declaration that reads itself is a hole, not a RefCell panic ([#3671](https://github.com/carrick-tools/carrick/issues/3671)) ([37e9dac](https://github.com/carrick-tools/carrick/commit/37e9dacf46dc3d8b1135e041b13e49097fc140d6))
* **scanner:** a route path held in a binding with a literal default is served there ([#3191](https://github.com/carrick-tools/carrick/issues/3191)) ([#3607](https://github.com/carrick-tools/carrick/issues/3607)) ([cdca45b](https://github.com/carrick-tools/carrick/commit/cdca45b8f0c29a4944ca07757b83a6ac6e6b2c12))

## [0.3.151](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.150...carrick-v0.3.151) (2026-11-09)


### Features

* **graphql:** decorated root fields are GraphQL producers (SB1) ([#3579](https://github.com/carrick-tools/carrick/issues/3579)) ([b98a115](https://github.com/carrick-tools/carrick/commit/b98a1155189370799895b53ab5d55e9870d66dae))
* **npm:** an existing global carrick upgrades itself at session start (S5) ([#3588](https://github.com/carrick-tools/carrick/issues/3588)) ([118f8e7](https://github.com/carrick-tools/carrick/commit/118f8e784860921d04cc2ede827930924574907a))
* **resolve:** an omitted argument is the parameter's default ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S2b-2) ([#3565](https://github.com/carrick-tools/carrick/issues/3565)) ([7987222](https://github.com/carrick-tools/carrick/commit/7987222e08b28dae80ad0a2c1c3e708fae66b990))
* **resolve:** bound arguments of a bind fill the leading parameters ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S4d-b) ([#3612](https://github.com/carrick-tools/carrick/issues/3612)) ([f24b1b8](https://github.com/carrick-tools/carrick/commit/f24b1b8d9fe9f13a6750520f11729023f47fa169))
* **resolver:** ??= and ||= are placed writes; a written let reads every value ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S2b-4) ([#3580](https://github.com/carrick-tools/carrick/issues/3580)) ([3bce0d7](https://github.com/carrick-tools/carrick/commit/3bce0d75fe2d04e8eeb04d8c75cf3d600b288eb8))
* **resolver:** a callee read off a kept object's entry is that entry's value ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S4b) ([#3626](https://github.com/carrick-tools/carrick/issues/3626)) ([3c6153b](https://github.com/carrick-tools/carrick/commit/3c6153bb4ccf4d8c3a310338bc49d0e7187cb7ec))
* **resolver:** a destructuring assignment is a placed write of its key's value ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S2b-5) ([#3602](https://github.com/carrick-tools/carrick/issues/3602)) ([c3f6a68](https://github.com/carrick-tools/carrick/commit/c3f6a68ad828742e70c86270c9b387302abb4173))
* **resolver:** a getter names the value it returns ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S2b-7) ([#3583](https://github.com/carrick-tools/carrick/issues/3583)) ([154108d](https://github.com/carrick-tools/carrick/commit/154108da06bc559d80048d013b4ea718c0bdde45))
* **resolver:** a member call on an object a factory returns enters the function at that key ([#2448](https://github.com/carrick-tools/carrick/issues/2448) T0, T1) ([#3604](https://github.com/carrick-tools/carrick/issues/3604)) ([aa27f9b](https://github.com/carrick-tools/carrick/commit/aa27f9be1032ca38a248b8b193e113a28dbfad78))
* **resolver:** a method a maker call binds is the site's method; a function a local factory returns is read ([#2448](https://github.com/carrick-tools/carrick/issues/2448) T2) ([#3627](https://github.com/carrick-tools/carrick/issues/3627)) ([4c2add1](https://github.com/carrick-tools/carrick/commit/4c2add160aaf768f34add9e541b0e7782296b1af))
* **resolver:** a send through a value typed as a labelled export reaches that export ([#2448](https://github.com/carrick-tools/carrick/issues/2448) T3b) ([#3615](https://github.com/carrick-tools/carrick/issues/3615)) ([3f66171](https://github.com/carrick-tools/carrick/commit/3f66171ac8b9b78509eb18922468e4ee4c84e4fc))
* **resolver:** several stated names write one fact row each ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S2b-8) ([#3601](https://github.com/carrick-tools/carrick/issues/3601)) ([04ff8c6](https://github.com/carrick-tools/carrick/commit/04ff8c682852a02bbac47ccf62fff39c6a810684))
* **resolve:** the language's call and apply shift the parameters ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S4d) ([#3584](https://github.com/carrick-tools/carrick/issues/3584)) ([bc44f04](https://github.com/carrick-tools/carrick/commit/bc44f0481ccd48f307a98ccda3d9309269a0dcc5))
* **rpc:** a call through a const alias of a verified router member collects its procedures ([#3639](https://github.com/carrick-tools/carrick/issues/3639)) ([feab99b](https://github.com/carrick-tools/carrick/commit/feab99b4d9a9c2537fb055f4f0beed04ba780145))
* **rpc:** a verified merges scope serves each argument's procedures at the caller's level (ZR2-S) ([#3647](https://github.com/carrick-tools/carrick/issues/3647)) ([6bd608a](https://github.com/carrick-tools/carrick/commit/6bd608a91db98a296b14af3a71a4483d2c40ca7e))
* **scanner:** a client's base is read through the value resolver ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S5a) ([#3632](https://github.com/carrick-tools/carrick/issues/3632)) ([5c5b538](https://github.com/carrick-tools/carrick/commit/5c5b5381f8e11607a368529d5a99fcec6abcdfee))
* **scanner:** a walk root's base follows the reader's agreement ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S5b) ([#3645](https://github.com/carrick-tools/carrick/issues/3645)) ([ed7b52f](https://github.com/carrick-tools/carrick/commit/ed7b52fff2a614aeac10509aff4f3679a2e58dab))
* **scanner:** mark a request for a file the service serves statically ([#1989](https://github.com/carrick-tools/carrick/issues/1989)) ([#3593](https://github.com/carrick-tools/carrick/issues/3593)) ([bd4aebf](https://github.com/carrick-tools/carrick/commit/bd4aebff064f9c15636ef2cd8186f4bdea016a71))
* **sidecar:** a declared unknown on the receiving side is an open member (A2-1) ([#3302](https://github.com/carrick-tools/carrick/issues/3302)) ([aab9bcd](https://github.com/carrick-tools/carrick/commit/aab9bcd8dbcdc54c2c9cdd51a799ea6f680ed20f))


### Bug Fixes

* a jsconfig beside a tsconfig that does not list the file governs it ([#3618](https://github.com/carrick-tools/carrick/issues/3618)) ([73e0da0](https://github.com/carrick-tools/carrick/commit/73e0da0f746559c9a5d442b76b349c0889291522))
* a literal route registration keeps its row over a loop template of the same path ([#3619](https://github.com/carrick-tools/carrick/issues/3619)) ([5ed452d](https://github.com/carrick-tools/carrick/commit/5ed452dc73bddcca1d6b456130e128db6983b6ab))
* a name declared again at the same spec moves only its own service's detection ([#3622](https://github.com/carrick-tools/carrick/issues/3622)) ([#3644](https://github.com/carrick-tools/carrick/issues/3644)) ([175a22e](https://github.com/carrick-tools/carrick/commit/175a22eb3c13afd70cf65a08c47e2db2f373e780))
* an added workspace package moves only the services that load it ([#3630](https://github.com/carrick-tools/carrick/issues/3630)) ([d0adb12](https://github.com/carrick-tools/carrick/commit/d0adb12ee3dbe2db4f9c92d3e36bb7c0c69909d1))
* **call-graph:** a bare call the resolver cannot place asks the compiler (carrick[#3446](https://github.com/carrick-tools/carrick/issues/3446) 2b) ([#3613](https://github.com/carrick-tools/carrick/issues/3613)) ([b9ea41f](https://github.com/carrick-tools/carrick/commit/b9ea41fdbd70c21fbc128b9764e366389a159b1f))
* **call-through:** a hook's model row gives way to the leaf row inside its callback ([#3638](https://github.com/carrick-tools/carrick/issues/3638)) ([dd00fa6](https://github.com/carrick-tools/carrick/commit/dd00fa687c98db6df661eb885caf9b91f758e5c6))
* **call-through:** the leaf row wins over a model row at the enclosing call with the exact path ([#3640](https://github.com/carrick-tools/carrick/issues/3640)) ([#3646](https://github.com/carrick-tools/carrick/issues/3646)) ([d61fb3b](https://github.com/carrick-tools/carrick/commit/d61fb3b7beff2c38b64bfd39cf26edd51a02a6a1))
* **ci:** the wiring check reads each shard's targets as --test pairs, so a glued name fails it ([#3621](https://github.com/carrick-tools/carrick/issues/3621)) ([f03185d](https://github.com/carrick-tools/carrick/commit/f03185d3a1908bcbf7aa39f67069259d606020b8))
* **graphql:** a document file whose compiled declaration its service holds writes no consumer row (FS-G3) ([#3614](https://github.com/carrick-tools/carrick/issues/3614)) ([8e66d09](https://github.com/carrick-tools/carrick/commit/8e66d099d39a69ca1c2417ca6fecc3b670e2fd41))
* **handler-span:** place a trace or library-fact row's handler from the call at its line ([#3655](https://github.com/carrick-tools/carrick/issues/3655)) ([#3657](https://github.com/carrick-tools/carrick/issues/3657)) ([6020408](https://github.com/carrick-tools/carrick/commit/6020408922a7a141b8333468f111ae91ef2941d5))
* **hook:** drop removed-worktree files from Stop's change list ([#3595](https://github.com/carrick-tools/carrick/issues/3595) A) ([#3596](https://github.com/carrick-tools/carrick/issues/3596)) ([a820280](https://github.com/carrick-tools/carrick/commit/a8202800bffda2fcf9a57cd6977feec980a9c0f0))
* **join:** a call to a host no service declares internal never pairs by path ([#3468](https://github.com/carrick-tools/carrick/issues/3468)) ([#3625](https://github.com/carrick-tools/carrick/issues/3625)) ([c71aec0](https://github.com/carrick-tools/carrick/commit/c71aec022e2e69d26c5c42fb384c832b29a08ce3))
* **library-sites:** a module or imported client is read beside a name a scope below declares again ([#3559](https://github.com/carrick-tools/carrick/issues/3559)) ([#3624](https://github.com/carrick-tools/carrick/issues/3624)) ([d3783f8](https://github.com/carrick-tools/carrick/commit/d3783f8310c5e3003655447c81c3d058a38c0971))
* **library-store:** read a linked package through the install that linked it ([#3574](https://github.com/carrick-tools/carrick/issues/3574)) ([e4466af](https://github.com/carrick-tools/carrick/commit/e4466af2c6c4013280aa47413ac4b1183718e070))
* **local:** check a worktree file as its repo's file, read from the worktree ([#3595](https://github.com/carrick-tools/carrick/issues/3595)) ([#3598](https://github.com/carrick-tools/carrick/issues/3598)) ([f8f356b](https://github.com/carrick-tools/carrick/commit/f8f356b450aee152bffccb80f3aaab280ffe3a23))
* **plugin:** key the settings stamp per file so a second repo is not skipped (self-update S2) ([#3589](https://github.com/carrick-tools/carrick/issues/3589)) ([6a89243](https://github.com/carrick-tools/carrick/commit/6a8924380b8510e9275d7fe16530d3f2561ffc8d))
* **plugin:** session start never writes a tracked file; it names it instead (self-update S1) ([#3591](https://github.com/carrick-tools/carrick/issues/3591)) ([767fe87](https://github.com/carrick-tools/carrick/commit/767fe87ba585eea9552105f4c2f7b89c86b9b9a1))
* **pr-delta:** a handler path only documentation still states is removed ([#3252](https://github.com/carrick-tools/carrick/issues/3252)) ([#3610](https://github.com/carrick-tools/carrick/issues/3610)) ([4979183](https://github.com/carrick-tools/carrick/commit/4979183ecb6623433be28f075a8562ecad47cb1d))
* **preflight:** know bun.lock and bun.lockb ([#3289](https://github.com/carrick-tools/carrick/issues/3289), bun half) ([#3585](https://github.com/carrick-tools/carrick/issues/3585)) ([fc61300](https://github.com/carrick-tools/carrick/commit/fc6130071ab0119ae4d4da3a42c9f3bc9a4d1b82))
* read a parameter a nested callback captures where its owner declares it (K3d) ([#3586](https://github.com/carrick-tools/carrick/issues/3586)) ([06cced8](https://github.com/carrick-tools/carrick/commit/06cced8652af68aa572d70342b80365889470cd0))
* **resolver:** a hop the rows resolve is placed where the call graph has none (S4b-3b) ([#3648](https://github.com/carrick-tools/carrick/issues/3648)) ([28ab034](https://github.com/carrick-tools/carrick/commit/28ab0340677e083733848d96bb0935924ce5a580))
* **resolver:** a module-private object is read whatever the service's exports are (S4b-3a) ([#3634](https://github.com/carrick-tools/carrick/issues/3634)) ([6ae7bb8](https://github.com/carrick-tools/carrick/commit/6ae7bb8a4a9fc0c68043970fe03cc11fcf817627))
* **resolver:** a written options object reads as unread, not a hole (S5a regression) ([#3650](https://github.com/carrick-tools/carrick/issues/3650)) ([bf474b6](https://github.com/carrick-tools/carrick/commit/bf474b6529d7f1e03c09e8740f10d1b46aa5562c))
* **scanner:** a local receiver reads only its own binding's uses ([#3547](https://github.com/carrick-tools/carrick/issues/3547) S2) ([#3582](https://github.com/carrick-tools/carrick/issues/3582)) ([0f2b92d](https://github.com/carrick-tools/carrick/commit/0f2b92d7e1a98a920dab394cdbc5aef30c13d6e1))
* **scanner:** a standing candidate with no reader row joins the graph ([#3609](https://github.com/carrick-tools/carrick/issues/3609)) ([9bee84c](https://github.com/carrick-tools/carrick/commit/9bee84cc6cfee800022fafe10130b83295260848))
* **scanner:** place declared operations at their handler and type them there ([#2076](https://github.com/carrick-tools/carrick/issues/2076)) ([#3590](https://github.com/carrick-tools/carrick/issues/3590)) ([439dce6](https://github.com/carrick-tools/carrick/commit/439dce6261be7400b8892f83db340696a3207177))
* **scanner:** server-framework calls leave request members by span start (SPAN-1) ([#3600](https://github.com/carrick-tools/carrick/issues/3600)) ([1cdffa6](https://github.com/carrick-tools/carrick/commit/1cdffa6bc70c77b8ea1d5caf49665ccf678a63b3))
* **scanner:** the instance walk reads a sibling service's files ([#3527](https://github.com/carrick-tools/carrick/issues/3527) S5) ([#3581](https://github.com/carrick-tools/carrick/issues/3581)) ([ab9d428](https://github.com/carrick-tools/carrick/commit/ab9d428df825c30b407bbc4baf5049516856ccfb))
* **sidecar:** outside-root anchor source_file resolves absolute (A2-0a) ([#3309](https://github.com/carrick-tools/carrick/issues/3309)) ([72b804b](https://github.com/carrick-tools/carrick/commit/72b804b512986476119eaed97d9b77b5bc6c62e7))
* **sidecar:** self-check resolves a sibling package's own dependencies from its source ([#3633](https://github.com/carrick-tools/carrick/issues/3633)) ([c856735](https://github.com/carrick-tools/carrick/commit/c85673519988ea661d8f56211643dc41c61e2066))


### Refactoring

* **guards:** the dispatch chains read the one shared caller index ([#3628](https://github.com/carrick-tools/carrick/issues/3628)) ([0724edb](https://github.com/carrick-tools/carrick/commit/0724edb481f98b226714a8009fbf789d034145bc))

## [0.3.150](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.149...carrick-v0.3.150) (2026-11-08)


### Features

* **compiler-engine:** decorated and first names for GraphQL decorator ops (SB0-S) ([#3575](https://github.com/carrick-tools/carrick/issues/3575)) ([6af7173](https://github.com/carrick-tools/carrick/commit/6af717357e015d73696354eff53efb2d2a8f11a4))
* **resolve:** GraphQL document sites read through the value resolver ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S9) ([#3569](https://github.com/carrick-tools/carrick/issues/3569)) ([123e34e](https://github.com/carrick-tools/carrick/commit/123e34e9de5467520eea1234916f615a401899f1))
* **resolver:** a static class field names its value ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S2b-6) ([#3578](https://github.com/carrick-tools/carrick/issues/3578)) ([4562381](https://github.com/carrick-tools/carrick/commit/4562381e66e873be4a4806c082d9d996dace48e2))
* **scanner:** read a maker-bound name at the maker and join it to each send ([#3527](https://github.com/carrick-tools/carrick/issues/3527) S4) ([#3566](https://github.com/carrick-tools/carrick/issues/3566)) ([f042b39](https://github.com/carrick-tools/carrick/commit/f042b3977ffa26a7b9408e7377bf5927dd2e2161))


### Bug Fixes

* **discovery:** S2 relanded; a call that hands its callee a function it keeps is not finished ([#3527](https://github.com/carrick-tools/carrick/issues/3527)) ([#3570](https://github.com/carrick-tools/carrick/issues/3570)) ([d20661a](https://github.com/carrick-tools/carrick/commit/d20661a151240a34fb89d95cee6fc63fa19538c7))
* **library-store:** ask an npm alias under its real package and version ([#3571](https://github.com/carrick-tools/carrick/issues/3571)) ([5f66e2f](https://github.com/carrick-tools/carrick/commit/5f66e2f160bdc5c8a3cffbbbda74787f3827a806))
* **library-store:** read bun.lock for the provenance rule; name bun.lockb as unreadable ([#3573](https://github.com/carrick-tools/carrick/issues/3573)) ([3f1264d](https://github.com/carrick-tools/carrick/commit/3f1264db4d6eed5795e603a18453ff5d18f117e4))
* **npm:** Stop hook ignores other worktrees and stops repeating answered gaps ([#3577](https://github.com/carrick-tools/carrick/issues/3577)) ([abda8d9](https://github.com/carrick-tools/carrick/commit/abda8d923ce9a5d716a68829ed7f2b063ce883d1)), closes [#3543](https://github.com/carrick-tools/carrick/issues/3543)
* the method a value-hop call writes fills the returned function's own parameter ([#3572](https://github.com/carrick-tools/carrick/issues/3572)) ([4def2bd](https://github.com/carrick-tools/carrick/commit/4def2bd87ec81f885418471e58de0bf2ce1662ad))

## [0.3.149](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.148...carrick-v0.3.149) (2026-11-08)


### Features

* a method decorator written as an op is a listener ([#3043](https://github.com/carrick-tools/carrick/issues/3043), socket) ([#3557](https://github.com/carrick-tools/carrick/issues/3557)) ([bf84b66](https://github.com/carrick-tools/carrick/commit/bf84b666065bbb934f786432055c979e270760cb))
* **resolve:** ?: ?? || names read through the resolver ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S2b-1) ([#3563](https://github.com/carrick-tools/carrick/issues/3563)) ([75ded76](https://github.com/carrick-tools/carrick/commit/75ded762d5945d64295e782ce5183936e65af147))
* **resolve:** a destructured declaration names its key's value ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S2b-3) ([#3561](https://github.com/carrick-tools/carrick/issues/3561)) ([405fd66](https://github.com/carrick-tools/carrick/commit/405fd6617faf392abdfa3effbb4b2a8fe56ad544))
* **resolve:** a library member held as a value reaches its op ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S4a) ([#3564](https://github.com/carrick-tools/carrick/issues/3564)) ([43a610f](https://github.com/carrick-tools/carrick/commit/43a610f1e2eeeddec660ef327bcbe9ea5da70ee4))
* **resolve:** a receiver an own function returns is what the function returns ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S3c) ([#3546](https://github.com/carrick-tools/carrick/issues/3546)) ([6736ee7](https://github.com/carrick-tools/carrick/commit/6736ee7c8e2c7410f95e6a0f8f9c02783bd4faef))
* **resolve:** names onto the value resolver; the name fold deleted ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S2) ([#3542](https://github.com/carrick-tools/carrick/issues/3542)) ([f0f6496](https://github.com/carrick-tools/carrick/commit/f0f6496d50f63f394aeeab4fdcbfc5a7e224cc8d))
* **resolver:** a closure reads its factory's parameters from the call that made it ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S0b) ([#3556](https://github.com/carrick-tools/carrick/issues/3556)) ([9fe7bd0](https://github.com/carrick-tools/carrick/commit/9fe7bd0c5bf26988d2f7fc0874bf2128c4ed0421))
* **scanner:** read constructor bodies and reach them from new and super ([#3527](https://github.com/carrick-tools/carrick/issues/3527) S2) ([#3544](https://github.com/carrick-tools/carrick/issues/3544)) ([6ff44af](https://github.com/carrick-tools/carrick/commit/6ff44af63a6da8a123e290b3e7334ebed4fca68d))
* **sidecar:** typed_decl row for a call through a value typed as a function ([#2448](https://github.com/carrick-tools/carrick/issues/2448) T3a) ([#3549](https://github.com/carrick-tools/carrick/issues/3549)) ([63aa26a](https://github.com/carrick-tools/carrick/commit/63aa26a3cceac1e7c29dbab5264f896d74b592bc))


### Bug Fixes

* **discovery:** read an inherited listener under the class its receiver holds ([#3554](https://github.com/carrick-tools/carrick/issues/3554)) ([416a71f](https://github.com/carrick-tools/carrick/commit/416a71f1633cdfb5c9b4d05e2c396c06de6ec230)), closes [#3390](https://github.com/carrick-tools/carrick/issues/3390)
* **graphql:** a declaration holding document text in a property is a document ([#3555](https://github.com/carrick-tools/carrick/issues/3555)) ([caf523f](https://github.com/carrick-tools/carrick/commit/caf523fec86b81c61fcd0dddb6d33dfefd1bd9e8))
* **resolve:** the nearest config that lists a file governs it, in the scanner and the sidecar ([#3497](https://github.com/carrick-tools/carrick/issues/3497) S2) ([#3533](https://github.com/carrick-tools/carrick/issues/3533)) ([347e64e](https://github.com/carrick-tools/carrick/commit/347e64e3ccfebe1201d31a8f2540ebe20a515787))
* **scanner:** a const-bound class expression is read as that class ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S4e) ([#3562](https://github.com/carrick-tools/carrick/issues/3562)) ([6222332](https://github.com/carrick-tools/carrick/commit/62223320b921d153a7ca2547643eb548b60daef6))
* **sidecar:** read a receive in the new form (S-3139b) ([#3548](https://github.com/carrick-tools/carrick/issues/3548)) ([6482960](https://github.com/carrick-tools/carrick/commit/6482960f00eb8be185dee6c0ebf458cb2a3b5715))
* **site-rows:** a fact socket row takes its site only from a socket-pass row of the same operation ([#3567](https://github.com/carrick-tools/carrick/issues/3567)) ([08102d0](https://github.com/carrick-tools/carrick/commit/08102d076284aaebe11ea3c5e0764bfc4107db8c))


### Refactoring

* **resolver:** the receiver walk reads the value lowering ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S3a) ([#3552](https://github.com/carrick-tools/carrick/issues/3552)) ([1023a94](https://github.com/carrick-tools/carrick/commit/1023a9452c554ec44ed6ca82c8f9a4915a2b54df))


### CI/CD

* Deno and cargo tools without GitHub release downloads ([#3545](https://github.com/carrick-tools/carrick/issues/3545)) ([f500b8a](https://github.com/carrick-tools/carrick/commit/f500b8a8083e28eedb1c1c21db7d00587c5ff48b))

## [0.3.148](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.147...carrick-v0.3.148) (2026-11-08)


### Features

* **resolve:** a function's own reassigned let reads through the binding table ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S1b) ([#3524](https://github.com/carrick-tools/carrick/issues/3524)) ([de32696](https://github.com/carrick-tools/carrick/commit/de3269668d0f8d4c7891cb9351b3034e846a0fdb))
* **resolve:** one binding table and write census; module const and let read every write ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S1) ([#3521](https://github.com/carrick-tools/carrick/issues/3521)) ([dc6a134](https://github.com/carrick-tools/carrick/commit/dc6a134f649de74bd3984d82804ca3c878416a52))
* **scanner:** a returned request in an uncalled builder is a candidate call row ([#3470](https://github.com/carrick-tools/carrick/issues/3470)) ([#3525](https://github.com/carrick-tools/carrick/issues/3525)) ([37daff0](https://github.com/carrick-tools/carrick/commit/37daff0b54c5b5509d815c3bd564bdbf79b223a9))


### Bug Fixes

* **check:** the type check carries each non-HTTP row's name scope into its pool ([#3520](https://github.com/carrick-tools/carrick/issues/3520)) ([#3526](https://github.com/carrick-tools/carrick/issues/3526)) ([461bcea](https://github.com/carrick-tools/carrick/commit/461bcead543bffd2837dc422bf9257e44fc7e457))
* **local:** a route whose only callers are built requests is not "nothing type-checked" ([#3532](https://github.com/carrick-tools/carrick/issues/3532)) ([#3537](https://github.com/carrick-tools/carrick/issues/3537)) ([c3de04e](https://github.com/carrick-tools/carrick/commit/c3de04edad915b629fb47cc363c0fa0e0f8e6094))
* **scanner:** store route paths in canonical form ([#3522](https://github.com/carrick-tools/carrick/issues/3522)) ([#3535](https://github.com/carrick-tools/carrick/issues/3535)) ([d464dff](https://github.com/carrick-tools/carrick/commit/d464dff5e4dcd27996baa43b5b45dd567c085db0))
* **sidecar:** a repo failure helper's argument is not the success body ([#3523](https://github.com/carrick-tools/carrick/issues/3523)) ([#3528](https://github.com/carrick-tools/carrick/issues/3528)) ([fbb9fa1](https://github.com/carrick-tools/carrick/commit/fbb9fa113e3dd1c3eaac8a1d1df70f26d52cc584))


### Refactoring

* **check:** the type check pairs through PairingPool ([#3496](https://github.com/carrick-tools/carrick/issues/3496) slice 3) ([#3519](https://github.com/carrick-tools/carrick/issues/3519)) ([6e92553](https://github.com/carrick-tools/carrick/commit/6e925532b2d3650a553e6f32ba391f5fdc735dde))
* **match:** identity readers use route_identity, clean_path uses canonical_path ([#3496](https://github.com/carrick-tools/carrick/issues/3496) slice 2b) ([#3517](https://github.com/carrick-tools/carrick/issues/3517)) ([27190d1](https://github.com/carrick-tools/carrick/commit/27190d13f36fd15409baa77a9b166e9a912ba021))
* **scanner:** one message row-key function for both row writers ([#3498](https://github.com/carrick-tools/carrick/issues/3498)) ([#3531](https://github.com/carrick-tools/carrick/issues/3531)) ([65b9895](https://github.com/carrick-tools/carrick/commit/65b9895078ed0122d251e541a112d7f3769d4750))
* **sidecar:** one helper for the function body a call runs ([#3500](https://github.com/carrick-tools/carrick/issues/3500) step 1) ([#3529](https://github.com/carrick-tools/carrick/issues/3529)) ([a0167f4](https://github.com/carrick-tools/carrick/commit/a0167f432f05f79e1269d9b32600c160d3807055))
* **sidecar:** share toPosix, constituentsOf, packageNameOf and expandOriginOf instead of copies (reuse audit 13, 14, 15, 17) ([#3534](https://github.com/carrick-tools/carrick/issues/3534)) ([b7458c0](https://github.com/carrick-tools/carrick/commit/b7458c0c863e63496251e8993466fe17e07b4ead))

## [0.3.147](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.146...carrick-v0.3.147) (2026-11-07)


### Features

* **hooks:** Stop states the session's contract check from the per-file re-checks ([#3466](https://github.com/carrick-tools/carrick/issues/3466)) ([#3474](https://github.com/carrick-tools/carrick/issues/3474)) ([3704f36](https://github.com/carrick-tools/carrick/commit/3704f360a1d2c2c209c69c8eb9af39eddc465b0e))
* **index:** store a traced route's address chain in the blob (address chain S1) ([#3462](https://github.com/carrick-tools/carrick/issues/3462)) ([cd83e2a](https://github.com/carrick-tools/carrick/commit/cd83e2a98405185e51fd0aca1e2fac225e45dde4))
* **match:** one pairing function for every protocol, with pinned vectors ([#3496](https://github.com/carrick-tools/carrick/issues/3496) slice 1) ([#3508](https://github.com/carrick-tools/carrick/issues/3508)) ([386a7c8](https://github.com/carrick-tools/carrick/commit/386a7c8159da2f8864e31dc4cf9137d67c3899bc))


### Bug Fixes

* **derive:** derived carrick.json names the governing config ([#3497](https://github.com/carrick-tools/carrick/issues/3497) S1) ([#3507](https://github.com/carrick-tools/carrick/issues/3507)) ([3a4af1d](https://github.com/carrick-tools/carrick/commit/3a4af1de2c207624de2aa6a979d19a0bef70b515))
* **discovery:** an export label and a type label on one declaration are one op ([#3044](https://github.com/carrick-tools/carrick/issues/3044) S2) ([#3487](https://github.com/carrick-tools/carrick/issues/3487)) ([df75afb](https://github.com/carrick-tools/carrick/commit/df75afb258484ab9e8e68e14d27ae88dfa97d503))
* **graphql:** document passes resolve aliases under the service's tsconfig ([#3497](https://github.com/carrick-tools/carrick/issues/3497) S3) ([#3505](https://github.com/carrick-tools/carrick/issues/3505)) ([f8eeb8b](https://github.com/carrick-tools/carrick/commit/f8eeb8bc4834b6ba789fcac844d1aa335f1fc4a6))
* **instances:** a client's base comes from its instance's maker wherever the walk ends there ([#3488](https://github.com/carrick-tools/carrick/issues/3488)) ([#3492](https://github.com/carrick-tools/carrick/issues/3492)) ([946b8d1](https://github.com/carrick-tools/carrick/commit/946b8d193b4a069dea0a59a33728e5cee190fa19))
* **instances:** a field holding a maker's instance is that instance ([#3489](https://github.com/carrick-tools/carrick/issues/3489) W1) ([#3491](https://github.com/carrick-tools/carrick/issues/3491)) ([3d79509](https://github.com/carrick-tools/carrick/commit/3d79509bf2129533374318a257ed5b9cb993dfa7))
* **instances:** a getter holds what it returns ([#3489](https://github.com/carrick-tools/carrick/issues/3489) W4) ([#3512](https://github.com/carrick-tools/carrick/issues/3512)) ([560471d](https://github.com/carrick-tools/carrick/commit/560471d8654d36ff7b75c2837f777415779cded4))
* **instances:** a module alias or destructured key holds its source instance ([#3489](https://github.com/carrick-tools/carrick/issues/3489) W2) ([#3495](https://github.com/carrick-tools/carrick/issues/3495)) ([e655ff2](https://github.com/carrick-tools/carrick/commit/e655ff237595f8462db7eea7602a9c33e3cd33c9))
* **names:** fold names stated through let, enum members, constant keys and string built-ins ([#3484](https://github.com/carrick-tools/carrick/issues/3484)) ([339772a](https://github.com/carrick-tools/carrick/commit/339772ae5006014b17155e79ec3ec1c3863c4870))
* **recheck:** root files no service reads leave other services un-stale ([#3465](https://github.com/carrick-tools/carrick/issues/3465)) ([#3475](https://github.com/carrick-tools/carrick/issues/3475)) ([a51d3ed](https://github.com/carrick-tools/carrick/commit/a51d3ed3bd02f901cffc9f9cbd8c4bb43cc954b2))
* **sidecar:** an HTTP client op under the 1564 rules names its member declaration ([#3044](https://github.com/carrick-tools/carrick/issues/3044) S1) ([#3486](https://github.com/carrick-tools/carrick/issues/3486)) ([53205bc](https://github.com/carrick-tools/carrick/commit/53205bc7ec740a4291d42a22b3001897b22370b2))
* **sidecar:** service-root names include jsconfig.json ([#3497](https://github.com/carrick-tools/carrick/issues/3497) S0) ([#3506](https://github.com/carrick-tools/carrick/issues/3506)) ([c094492](https://github.com/carrick-tools/carrick/commit/c0944923306e048642f24a50959875986d6ccef8))
* **site-record:** an optional call keeps the record its plain twin has ([#3044](https://github.com/carrick-tools/carrick/issues/3044) S3) ([#3490](https://github.com/carrick-tools/carrick/issues/3490)) ([4ed077a](https://github.com/carrick-tools/carrick/commit/4ed077a500351bc214076c14047e170b596d9b56))
* **tests:** end two local-mode flakes: log before record, private TMPDIR ([#3494](https://github.com/carrick-tools/carrick/issues/3494)) ([01b87e4](https://github.com/carrick-tools/carrick/commit/01b87e415a65ca27286d4835711d07dd32854c42)), closes [#3456](https://github.com/carrick-tools/carrick/issues/3456)


### Refactoring

* **match:** the scanner pairs calls through pair_winners ([#3496](https://github.com/carrick-tools/carrick/issues/3496) slice 2) ([#3514](https://github.com/carrick-tools/carrick/issues/3514)) ([f99b922](https://github.com/carrick-tools/carrick/commit/f99b9222125f9b4fbc30e3d8d8966320696555c5))
* **resolve:** one value resolver, lifted from discovery's value walk ([#3504](https://github.com/carrick-tools/carrick/issues/3504) S0) ([#3513](https://github.com/carrick-tools/carrick/issues/3513)) ([8ca69c1](https://github.com/carrick-tools/carrick/commit/8ca69c12de68a70d5479e8e8f45234070b125784))

## [0.3.146](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.145...carrick-v0.3.146) (2026-11-06)


### Features

* a command-object send is a publisher row ([#3439](https://github.com/carrick-tools/carrick/issues/3439) T1) ([#3472](https://github.com/carrick-tools/carrick/issues/3472)) ([7586d69](https://github.com/carrick-tools/carrick/commit/7586d69f454d20676640c4222ea940dad0829bdc))
* **hook:** self-update refreshes the Carrick rules section in AGENTS.md ([#3430](https://github.com/carrick-tools/carrick/issues/3430)) ([391256a](https://github.com/carrick-tools/carrick/commit/391256a5a8801fb6c426f960ba7a17f0a5f2ab7a))
* **init:** rule 5 asks for check --changed only where another service reads the change ([#3457](https://github.com/carrick-tools/carrick/issues/3457)) ([eb4b133](https://github.com/carrick-tools/carrick/commit/eb4b133729c6220ec52519b4f4bf1e1fb347e557))
* **scan:** every scan runs the fact layer; delete its five switches ([#3283](https://github.com/carrick-tools/carrick/issues/3283) F1) ([#3395](https://github.com/carrick-tools/carrick/issues/3395)) ([20f96f4](https://github.com/carrick-tools/carrick/commit/20f96f4e3f53ec7c95cc5f8db60a7de5414a376d))
* **session-start:** name the hosted index the MCP answers from, and a copy HEAD holds back ([#3461](https://github.com/carrick-tools/carrick/issues/3461)) ([1a8dc87](https://github.com/carrick-tools/carrick/commit/1a8dc873dcb2cd959237996f99b102b5dd8d3f15))


### Bug Fixes

* **hooks:** Stop hook stops printing the reuse nudge, keeps the re-check wait ([#3436](https://github.com/carrick-tools/carrick/issues/3436)) ([#3460](https://github.com/carrick-tools/carrick/issues/3460)) ([921953f](https://github.com/carrick-tools/carrick/commit/921953fc4db16ecf2bbdf2e654e36b9761820001))
* **npm:** Codex session start refreshes the AGENTS.md rules section and skills ([#3458](https://github.com/carrick-tools/carrick/issues/3458)) ([f8ef343](https://github.com/carrick-tools/carrick/commit/f8ef343d7226f379fc290c27d6292db08324ecd3)), closes [#3435](https://github.com/carrick-tools/carrick/issues/3435)
* **scan:** a default-exported object's members are functions of the module ([#3370](https://github.com/carrick-tools/carrick/issues/3370)) ([#3409](https://github.com/carrick-tools/carrick/issues/3409)) ([14f5107](https://github.com/carrick-tools/carrick/commit/14f5107307a4e98286b13abf573a2f98d9a12521))
* **scan:** a helper's caller states the helper's request, and no response type for a mapped copy (C12) ([#3350](https://github.com/carrick-tools/carrick/issues/3350)) ([906f59b](https://github.com/carrick-tools/carrick/commit/906f59b0cec43f71aa436fdbc009c61ea1151a14))
* **scanner:** an optional call is a library site and a placed call ([#3399](https://github.com/carrick-tools/carrick/issues/3399)) ([cc280e0](https://github.com/carrick-tools/carrick/commit/cc280e0be685242e36c88ccc34677a06cb272209))
* **scan:** object-form and template-literal controller prefixes read as decorator routes ([#3426](https://github.com/carrick-tools/carrick/issues/3426)) ([3250706](https://github.com/carrick-tools/carrick/commit/3250706ce68d033459cdf55376ffe1efc190b9b4))
* **sidecar:** a model-located body behind an unresolved callee is a lead, not a type (N34) ([#3405](https://github.com/carrick-tools/carrick/issues/3405)) ([b0610ef](https://github.com/carrick-tools/carrick/commit/b0610ef7b74a27bde5d637b2a8bc9f8f374912d2))
* **sidecar:** platform body reads are decided by the receiver's declaration (N33) ([#3407](https://github.com/carrick-tools/carrick/issues/3407)) ([6e97664](https://github.com/carrick-tools/carrick/commit/6e97664e7401d4a43c8e2da5d76ea8682be42d4d))
* **trace:** fold a route path over nested template constants from other packages through the compiler ([#3455](https://github.com/carrick-tools/carrick/issues/3455)) ([19d7473](https://github.com/carrick-tools/carrick/commit/19d7473aa69522f72feb29ac80ec72439324723c))


### Refactoring

* **match:** internal-domain rule into carrick-match, wasm-exported ([#3441](https://github.com/carrick-tools/carrick/issues/3441)) ([#3467](https://github.com/carrick-tools/carrick/issues/3467)) ([05ac2a4](https://github.com/carrick-tools/carrick/commit/05ac2a42eab022ef65d076a8b1ef64057c3fb8b4))
* **npm:** one copy each of defaultExists, readStdin, isRecord, realPath and the snapshot repos reader ([#3445](https://github.com/carrick-tools/carrick/issues/3445)) ([6160527](https://github.com/carrick-tools/carrick/commit/6160527263c630c428948cc79c66140895607cf8))
* **router:** select file-routing conventions by declared dependency only (N7a) ([#3383](https://github.com/carrick-tools/carrick/issues/3383)) ([3c1c182](https://github.com/carrick-tools/carrick/commit/3c1c1825146a98a1fba4bcbb37a9d3cb23f2932f))
* **sidecar:** the compiler relates a consumer call's model symbol and stated root (N27 i, N30) ([#3406](https://github.com/carrick-tools/carrick/issues/3406)) ([72b676e](https://github.com/carrick-tools/carrick/commit/72b676ee36ce522f64599568bc3cb1705fe270d7))
* **url:** key an injected base on the base a row states (N14b) ([#3396](https://github.com/carrick-tools/carrick/issues/3396)) ([87890c0](https://github.com/carrick-tools/carrick/commit/87890c052c670bea8ea2d1eb5a548e8a87ac4ea2))

## [0.3.145](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.144...carrick-v0.3.145) (2026-11-06)


### Features

* **hook:** reuse message tells the agent to swap in the existing function ([#3346](https://github.com/carrick-tools/carrick/issues/3346)) ([aedd3a8](https://github.com/carrick-tools/carrick/commit/aedd3a82637f661dcb0131af34fc978868110969))
* **init:** write the measured Carrick rules block (carrick-cloud[#2991](https://github.com/carrick-tools/carrick/issues/2991)) ([#3415](https://github.com/carrick-tools/carrick/issues/3415)) ([b786ca5](https://github.com/carrick-tools/carrick/commit/b786ca55718f1364e7edf6c1a7dceba5a20b11ea))


### Bug Fixes

* **check:** a mount edit that re-keys an unchanged route file's routes names the calls it strands ([#3420](https://github.com/carrick-tools/carrick/issues/3420)) ([e69296d](https://github.com/carrick-tools/carrick/commit/e69296d5e750c0aed16e0c57dd3dc032fed22b72))
* **check:** an untouched call is no route only when its old producer's file changed ([#3416](https://github.com/carrick-tools/carrick/issues/3416)) ([eb00272](https://github.com/carrick-tools/carrick/commit/eb002723e1a9220323905673c9b69fd00d825001))
* **init:** rule 5 asks for check --changed when a change touches a contract ([#3428](https://github.com/carrick-tools/carrick/issues/3428)) ([587469b](https://github.com/carrick-tools/carrick/commit/587469b0011a9a20a34f2335497fb07df6a327af))
* **recheck:** the per-edit re-check applies the answers_lost guard ([#3418](https://github.com/carrick-tools/carrick/issues/3418)) ([641b60b](https://github.com/carrick-tools/carrick/commit/641b60bc1b0d7dd62733f038c09a964d9282fe3b))

## [0.3.144](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.143...carrick-v0.3.144) (2026-11-05)


### Features

* **check:** --no-rescan probe and per-budget re-check misses (B3-R) ([#3294](https://github.com/carrick-tools/carrick/issues/3294)) ([0da87eb](https://github.com/carrick-tools/carrick/commit/0da87ebf2f1a6c9993f6bdeb1e8ebac4906500ea))
* **discovery:** follow a call through an interface member into its implementations (refs [#2432](https://github.com/carrick-tools/carrick/issues/2432)) ([#3347](https://github.com/carrick-tools/carrick/issues/3347)) ([7045b64](https://github.com/carrick-tools/carrick/commit/7045b64edcd44edd79cf5daae1027b7041e71451))
* **init:** stop naming the scaffold tool in the laptop closing ([#3300](https://github.com/carrick-tools/carrick/issues/3300)) ([#3305](https://github.com/carrick-tools/carrick/issues/3305)) ([fe59711](https://github.com/carrick-tools/carrick/commit/fe597115c70a19d0aa83819a9c6645e10cb87a6e))
* **local-mode:** a re-check names the rows outside the edited file that the edit moved ([#1049](https://github.com/carrick-tools/carrick/issues/1049)) ([#3280](https://github.com/carrick-tools/carrick/issues/3280)) ([d3f5c75](https://github.com/carrick-tools/carrick/commit/d3f5c75055732471e2e2b551b7232c8431e245bf))
* **local-mode:** list the rows a change moved outside the changed files on a plain check ([#2998](https://github.com/carrick-tools/carrick/issues/2998)) ([#3308](https://github.com/carrick-tools/carrick/issues/3308)) ([2e0b239](https://github.com/carrick-tools/carrick/commit/2e0b239602164c2dfbb3a897ceeb5da728ff3349))
* **local-mode:** state whether the index was type-checked ([#3204](https://github.com/carrick-tools/carrick/issues/3204)) ([#3217](https://github.com/carrick-tools/carrick/issues/3217)) ([e4bbaf6](https://github.com/carrick-tools/carrick/commit/e4bbaf6645a7fff012c8ca502920c5a7b7741400))
* **npm:** background re-check queue and its runner (B3-N1) ([#3293](https://github.com/carrick-tools/carrick/issues/3293)) ([e9bae1d](https://github.com/carrick-tools/carrick/commit/e9bae1d4ac413e3ccf5d264e5297b9b2bc492840))
* **npm:** post-edit queues re-checks that need a re-scan and delivers answers late (B3-N2a) ([#3296](https://github.com/carrick-tools/carrick/issues/3296)) ([8852755](https://github.com/carrick-tools/carrick/commit/8852755c01b30fcfe8e5abf1a5d34f352a7fb5f0))
* **npm:** session start brings Carrick's hook entries and task skills up to date (B3-N3) ([#3292](https://github.com/carrick-tools/carrick/issues/3292)) ([7401865](https://github.com/carrick-tools/carrick/commit/7401865225678ac5ce2b10ea462ccfd9f08cde08))
* **npm:** Stop waits for the background re-check of the last edit (B3-N2b) ([#3295](https://github.com/carrick-tools/carrick/issues/3295)) ([0e4e683](https://github.com/carrick-tools/carrick/commit/0e4e683c50e80bea8492497e16d8f50e3aa2af7a))
* **scanner:** a call's result request takes the store's result label ([#2910](https://github.com/carrick-tools/carrick/issues/2910) slice 1) ([#2988](https://github.com/carrick-tools/carrick/issues/2988)) ([7c316fe](https://github.com/carrick-tools/carrick/commit/7c316fe2e02a711ede8dfcfe0d2a66d741faa993))


### Bug Fixes

* **call-through:** a leaf row states the path the wrapper filled in ([#3322](https://github.com/carrick-tools/carrick/issues/3322)) ([a02f9f5](https://github.com/carrick-tools/carrick/commit/a02f9f5c8f245f32e24979c8e5a62366b18340d0))
* **check:** the per-edit re-check states the edited file's no-route call ([#3352](https://github.com/carrick-tools/carrick/issues/3352)) ([b60abed](https://github.com/carrick-tools/carrick/commit/b60abed342e63a6e2296a1cb7568b5359c106a5c))
* derive skips a workspace pattern that matches no package ([#3319](https://github.com/carrick-tools/carrick/issues/3319)) ([7944b4e](https://github.com/carrick-tools/carrick/commit/7944b4ef8991d7bf1b5b5e8889d307d5b0af83d6))
* **dispatch:** a startsWith prefix tested with a method states a route (moves row R4) ([#3344](https://github.com/carrick-tools/carrick/issues/3344)) ([a1c3a2c](https://github.com/carrick-tools/carrick/commit/a1c3a2c1ecd9d9c6684b5b5d39a1ec6a6dd5c64f))
* **hooks:** drop the "run check --changed" clause once one ran after the last edit ([#3363](https://github.com/carrick-tools/carrick/issues/3363)) ([c1c0559](https://github.com/carrick-tools/carrick/commit/c1c055936ae4d0e882f0861b9ba9b6f2778e0c9d))
* **hook:** the post-edit line and the Stop nudge claim only what ran ([#3203](https://github.com/carrick-tools/carrick/issues/3203)) ([32c9dae](https://github.com/carrick-tools/carrick/commit/32c9daee674c05385fd720f97a12f128278733ac))
* **init:** remove the laptop lane; config comes only from Carrick ([#3361](https://github.com/carrick-tools/carrick/issues/3361)) ([#3368](https://github.com/carrick-tools/carrick/issues/3368)) ([a834e92](https://github.com/carrick-tools/carrick/commit/a834e92f1944842ec3b97344aaa86889d0dc54aa))
* **local:** the join reads its first repo's previous generation ([#3366](https://github.com/carrick-tools/carrick/issues/3366)) ([#3380](https://github.com/carrick-tools/carrick/issues/3380)) ([0ce1dd8](https://github.com/carrick-tools/carrick/commit/0ce1dd8310c7a391132818354548a0b02358323b))
* **mock:** the mock reader numbers source lines as the source does ([#3320](https://github.com/carrick-tools/carrick/issues/3320)) ([3accd0c](https://github.com/carrick-tools/carrick/commit/3accd0cf6b7de3ae21f75344d87e6d44c041b214))
* **npm:** ask for check --changed only when the change touches a contract ([#3402](https://github.com/carrick-tools/carrick/issues/3402)) ([#3403](https://github.com/carrick-tools/carrick/issues/3403)) ([2f7f15b](https://github.com/carrick-tools/carrick/commit/2f7f15ba5b1a755388eb51f57ef52c4d0fb1bfd7))
* **npm:** post-edit headline says when pairs were compared but none resolved ([#3349](https://github.com/carrick-tools/carrick/issues/3349)) ([f09e84d](https://github.com/carrick-tools/carrick/commit/f09e84deb47770fb899d10a61ce2382ea4256f3f))
* **scan:** a model call takes the verb the helper it reaches settles (C9, [#2676](https://github.com/carrick-tools/carrick/issues/2676)) ([#3354](https://github.com/carrick-tools/carrick/issues/3354)) ([893e203](https://github.com/carrick-tools/carrick/commit/893e203aba0916311c8ea6648568dc3c7bb6a35c))
* **scan:** on-path defects from the switch census (B11, B14) ([#3310](https://github.com/carrick-tools/carrick/issues/3310)) ([3a1dfba](https://github.com/carrick-tools/carrick/commit/3a1dfbacda052e82053075144b52ffc98670c9f3))
* **scan:** request summaries read a constant object's member functions ([#3356](https://github.com/carrick-tools/carrick/issues/3356)) ([#3369](https://github.com/carrick-tools/carrick/issues/3369)) ([9de7bc9](https://github.com/carrick-tools/carrick/commit/9de7bc92f686a7f3d44899bf5194ceb4c006c1cd))
* **sidecar:** decide framework machinery by declaration, not name (N8) ([#3324](https://github.com/carrick-tools/carrick/issues/3324)) ([476a82d](https://github.com/carrick-tools/carrick/commit/476a82d65dffd288878c22dd960990af9cd83989))
* **sidecar:** name the Deno cache folder from the workspace-relative path (cloud[#2928](https://github.com/carrick-tools/carrick/issues/2928)) ([#3353](https://github.com/carrick-tools/carrick/issues/3353)) ([f0e0f02](https://github.com/carrick-tools/carrick/commit/f0e0f0256f0eb4e0794410887767147fbf71351a))
* **sidecar:** no_payload_evidence detail names what the code decides now (carrick[#2472](https://github.com/carrick-tools/carrick/issues/2472) S7) ([#3303](https://github.com/carrick-tools/carrick/issues/3303)) ([b7691f6](https://github.com/carrick-tools/carrick/commit/b7691f632679e833954a216534a23177ea80136f))
* **sidecar:** no-tsconfig defaults resolve extensionless relative imports ([#3313](https://github.com/carrick-tools/carrick/issues/3313)) ([#3316](https://github.com/carrick-tools/carrick/issues/3316)) ([973eae8](https://github.com/carrick-tools/carrick/commit/973eae8d1e05c98e5178ad27532a5a45fe86f93d))
* **site-rows:** a fact site row replaces an old-path row at its call (refs [#3283](https://github.com/carrick-tools/carrick/issues/3283)) ([#3312](https://github.com/carrick-tools/carrick/issues/3312)) ([98d52c7](https://github.com/carrick-tools/carrick/commit/98d52c71bfd29eda3bb2ea2489d7e3754bde1780))


### Refactoring

* **analyzer:** delete the name-keyed body readers (N9) ([#3385](https://github.com/carrick-tools/carrick/issues/3385)) ([36941a5](https://github.com/carrick-tools/carrick/commit/36941a515fd6cfcdf1f065628b84f27be98bce0e))
* **analyzer:** read an env-var base off DataCall.base, delete the text recognisers (N14a) ([#3388](https://github.com/carrick-tools/carrick/issues/3388)) ([3b0a066](https://github.com/carrick-tools/carrick/commit/3b0a066f0f5171e517c083a377cdfd72879746a2))
* **scanner:** delete the unreachable call-site extractor (N23) ([#3382](https://github.com/carrick-tools/carrick/issues/3382)) ([05528cf](https://github.com/carrick-tools/carrick/commit/05528cf64f363a1fe35666aa4146b5e8e6dfe6d7))


### Performance

* **recheck:** one change listing shared by every service's reader check ([#3291](https://github.com/carrick-tools/carrick/issues/3291)) ([885d404](https://github.com/carrick-tools/carrick/commit/885d404c86f53dec73b85e5368c130ba9a0617c1))


### Documentation

* **site-rows:** module doc says a by-origin socket side is read from the instance (refs [#2439](https://github.com/carrick-tools/carrick/issues/2439)) ([#3298](https://github.com/carrick-tools/carrick/issues/3298)) ([3b11b4a](https://github.com/carrick-tools/carrick/commit/3b11b4a0a55f400c82ba4810f6bd5dd4729262fc))


### CI/CD

* auto-release workflow, off behind AUTO_RELEASE_ENABLED (T15) ([#3270](https://github.com/carrick-tools/carrick/issues/3270)) ([8f637d3](https://github.com/carrick-tools/carrick/commit/8f637d382c7f76fabbec9654c9380984d1b380d7))
* dispatch main's check when a push to main changes the scanner key ([#3271](https://github.com/carrick-tools/carrick/issues/3271)) ([2f6c05d](https://github.com/carrick-tools/carrick/commit/2f6c05dca610a6725020f7b5586b65b9c5589887))
* one build path (build.yml builds every PR head and merge-queue commit) ([#3269](https://github.com/carrick-tools/carrick/issues/3269)) ([ba63d40](https://github.com/carrick-tools/carrick/commit/ba63d40f16905be099dad7ba236932b85f20ea6f))
* same-key commits on main inherit the release-check verdict (carrick-cloud[#2916](https://github.com/carrick-tools/carrick/issues/2916) B) ([#3272](https://github.com/carrick-tools/carrick/issues/3272)) ([cd6f1e6](https://github.com/carrick-tools/carrick/commit/cd6f1e6b7f7630897b5c270bb55e0d6924c1755c))
* scanner key and version-only release-diff check (T12) ([#3268](https://github.com/carrick-tools/carrick/issues/3268)) ([12a3e55](https://github.com/carrick-tools/carrick/commit/12a3e55f70c67368fb5ecee61d87b57d44fb13cf))

## [0.3.143](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.142...carrick-v0.3.143) (2026-11-04)


### Features

* **local-mode:** a check keeps the walks of carried services it had to do (carrick[#3245](https://github.com/carrick-tools/carrick/issues/3245) T2) ([#3256](https://github.com/carrick-tools/carrick/issues/3256)) ([7bb1cd6](https://github.com/carrick-tools/carrick/commit/7bb1cd67e41b2dacef7f73d72a04bc434129a696))
* **local-mode:** a check where nothing the scan reads moved starts no re-scan ([#3260](https://github.com/carrick-tools/carrick/issues/3260)) ([8c05263](https://github.com/carrick-tools/carrick/commit/8c052635a7abd9df94b71ea6d2aa687afb289ef0))
* **local-mode:** the after-edit re-check reads the edited file's service and remembers a miss per service ([#3219](https://github.com/carrick-tools/carrick/issues/3219)) ([8c05263](https://github.com/carrick-tools/carrick/commit/8c052635a7abd9df94b71ea6d2aa687afb289ef0))


### Bug Fixes

* a killed check leaves no surface entry, and one left behind moves no scope ([#3250](https://github.com/carrick-tools/carrick/issues/3250)) ([7de27e9](https://github.com/carrick-tools/carrick/commit/7de27e93d327f005f5d2f6899f1b9939d139474a))
* **check:** report rows outside the changed files that the change broke ([#3257](https://github.com/carrick-tools/carrick/issues/3257)) ([8c05263](https://github.com/carrick-tools/carrick/commit/8c052635a7abd9df94b71ea6d2aa687afb289ef0))
* **local-mode:** a check on a machine that is not signed in says so instead of passing ([#3259](https://github.com/carrick-tools/carrick/issues/3259)) ([8c05263](https://github.com/carrick-tools/carrick/commit/8c052635a7abd9df94b71ea6d2aa687afb289ef0))
* **local-mode:** name a call whose handler moved and only documentation still serves ([#3258](https://github.com/carrick-tools/carrick/issues/3258)) ([8c05263](https://github.com/carrick-tools/carrick/commit/8c052635a7abd9df94b71ea6d2aa687afb289ef0))
* **pubsub:** library-stated pub/sub rows get a type manifest entry ([#3089](https://github.com/carrick-tools/carrick/issues/3089)) ([#3243](https://github.com/carrick-tools/carrick/issues/3243)) ([75fa683](https://github.com/carrick-tools/carrick/commit/75fa683f67df51b66acee670776cf9e69530dd25))
* **socket:** read inline socket payloads where they are written ([#3094](https://github.com/carrick-tools/carrick/issues/3094)) ([#3242](https://github.com/carrick-tools/carrick/issues/3242)) ([25c10a6](https://github.com/carrick-tools/carrick/commit/25c10a60137d06e146724284d45679cf17866c65))


### CI/CD

* slice pr_on_main_test across four shards ([#3265](https://github.com/carrick-tools/carrick/issues/3265)) ([8d872a2](https://github.com/carrick-tools/carrick/commit/8d872a2c2599cc7aa85a7a74d14c7ece33e2ec13))

## [0.3.142](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.141...carrick-v0.3.142) (2026-11-03)


### Features

* **call-graph:** every member call the resolver left without a target asks the compiler's call row ([#3210](https://github.com/carrick-tools/carrick/issues/3210)) ([39d066e](https://github.com/carrick-tools/carrick/commit/39d066ee8ebb5f072e24c4ed3e4338ec466db98b))
* **call-graph:** write the member calls the scan could not follow ([#3218](https://github.com/carrick-tools/carrick/issues/3218)) ([0e69acb](https://github.com/carrick-tools/carrick/commit/0e69acb56b8d92bdeb16ff9208cf5fded134574b))
* **pr-baseline:** mark the rows of a pairing a PR removed in the real run (part of [#3092](https://github.com/carrick-tools/carrick/issues/3092), S-B) ([#3214](https://github.com/carrick-tools/carrick/issues/3214)) ([1869c03](https://github.com/carrick-tools/carrick/commit/1869c03e5b43e8ec5ac270da43d5732bfcbb3554))
* **pr-delta:** the same-place passes list nothing for a service whose non-source inputs the PR changes ([#1712](https://github.com/carrick-tools/carrick/issues/1712)) ([#3227](https://github.com/carrick-tools/carrick/issues/3227)) ([3135012](https://github.com/carrick-tools/carrick/commit/3135012e7867ec2466c875c0b693ad8b538ca3a9))
* **pr-result:** every endpoint-delta row carries edge_source ([#3206](https://github.com/carrick-tools/carrick/issues/3206)) ([12727f1](https://github.com/carrick-tools/carrick/commit/12727f10379f8fc578f2fa11e0b3a11e227070b1))


### Bug Fixes

* a route path that writes its first segment keeps the reader's row ([#3237](https://github.com/carrick-tools/carrick/issues/3237)) ([#3238](https://github.com/carrick-tools/carrick/issues/3238)) ([e97d94f](https://github.com/carrick-tools/carrick/commit/e97d94fd2ba1a8552499233854a49414c0714fe3))
* **cli:** lsp and templates answer --help; check help states what a re-check sends ([#3241](https://github.com/carrick-tools/carrick/issues/3241)) ([11a009f](https://github.com/carrick-tools/carrick/commit/11a009f84f88920bbccb1197722e66ede2d1b2ee))
* **graphql:** read an operation's selection against its served schema ([#3201](https://github.com/carrick-tools/carrick/issues/3201)) ([55a0b83](https://github.com/carrick-tools/carrick/commit/55a0b83a8272541dbb9355151d954c5e26a9a507))
* **library-store:** ask about a package a service reaches only through its types ([#2588](https://github.com/carrick-tools/carrick/issues/2588)) ([#3208](https://github.com/carrick-tools/carrick/issues/3208)) ([3a6b5a7](https://github.com/carrick-tools/carrick/commit/3a6b5a7c99b6b16de556cd09deed1704666a6395))
* **pr-delta:** a removal the PR's rewrite leaves unread is a candidate, not a fact ([#3222](https://github.com/carrick-tools/carrick/issues/3222)) ([#3228](https://github.com/carrick-tools/carrick/issues/3228)) ([7c0c7a9](https://github.com/carrick-tools/carrick/commit/7c0c7a9ccae25e52ca078dc09ee33e89d2960d7c))
* **trace:** one rule decides which scope labels apply to a host call's receiver ends ([#3207](https://github.com/carrick-tools/carrick/issues/3207)) ([#3212](https://github.com/carrick-tools/carrick/issues/3212)) ([340cdfd](https://github.com/carrick-tools/carrick/commit/340cdfd9ef3cb23683cbb3821bb3b9212eaa05cc))


### Documentation

* **hosted:** use a neutral example name in the service-key comment ([#3239](https://github.com/carrick-tools/carrick/issues/3239)) ([7887837](https://github.com/carrick-tools/carrick/commit/788783734b7f0231b798eacd9df74a5e51131023))

## [0.3.141](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.140...carrick-v0.3.141) (2026-11-02)


### Features

* **findings:** mark pairings a PR removed that another service still uses (part of [#3092](https://github.com/carrick-tools/carrick/issues/3092), S-A) ([#3193](https://github.com/carrick-tools/carrick/issues/3193)) ([d81bca9](https://github.com/carrick-tools/carrick/commit/d81bca97c0894030285c3df7eaf0db7c0e3a0390))


### Bug Fixes

* **change-scope:** a copy carried across a version-only bump is current for a PR that edits a manifest ([#3176](https://github.com/carrick-tools/carrick/issues/3176)) ([#3194](https://github.com/carrick-tools/carrick/issues/3194)) ([d6ae308](https://github.com/carrick-tools/carrick/commit/d6ae308a2326b1a466c11e588ac717da5dc478eb))
* display labels and stated sources for GraphQL, socket and bus rows ([#3090](https://github.com/carrick-tools/carrick/issues/3090), [#3091](https://github.com/carrick-tools/carrick/issues/3091)) ([#3179](https://github.com/carrick-tools/carrick/issues/3179)) ([4ac2ad4](https://github.com/carrick-tools/carrick/commit/4ac2ad4f91c869942cc40d0d7c68a9e2feca98e8))
* **library-store,trace:** read pnpm 11+ installs and route paths written through a conditional ([#2386](https://github.com/carrick-tools/carrick/issues/2386)) ([#3182](https://github.com/carrick-tools/carrick/issues/3182)) ([0b90359](https://github.com/carrick-tools/carrick/commit/0b90359841ce87e2ffe9c92326c0b53ae94aeed7))
* **pr-baseline:** a risk sited only in files the PR did not change is on main ([#3178](https://github.com/carrick-tools/carrick/issues/3178)) ([52a62c0](https://github.com/carrick-tools/carrick/commit/52a62c093ecaef941c216a6908b0e882a561a0d0))
* **sidecar:** narrow a shared executor's response by the arguments each route passes it ([#2372](https://github.com/carrick-tools/carrick/issues/2372)) ([#3175](https://github.com/carrick-tools/carrick/issues/3175)) ([af2f628](https://github.com/carrick-tools/carrick/commit/af2f6288413f13443b77a7d2a3b7c0332281b569))
* **skills:** the reuse skill's audit call passes audit: true ([#3202](https://github.com/carrick-tools/carrick/issues/3202)) ([6f50133](https://github.com/carrick-tools/carrick/commit/6f501332ccc717903000b3b546dc77638345ddef))
* **trace:** guessed route paths drop to possible calls; trace wins over a disagreeing model row ([#3195](https://github.com/carrick-tools/carrick/issues/3195)) ([aa06d1f](https://github.com/carrick-tools/carrick/commit/aa06d1f05c297ac48e552357cc952750a5623268))
* **trace:** read plugin routes when a package's factory is labelled under two names ([#3185](https://github.com/carrick-tools/carrick/issues/3185)) ([#3189](https://github.com/carrick-tools/carrick/issues/3189)) ([161cd70](https://github.com/carrick-tools/carrick/commit/161cd70ff855313c4d316b0f10511b9d95d8de97))
* **types:** type a loop-registered route for its own element ([#1029](https://github.com/carrick-tools/carrick/issues/1029)) ([#3187](https://github.com/carrick-tools/carrick/issues/3187)) ([80b7d60](https://github.com/carrick-tools/carrick/commit/80b7d607e8505e33dcfce7e76b7e3c5adf27ca50))

## [0.3.140](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.139...carrick-v0.3.140) (2026-11-02)


### Features

* **settle:** settle a reached pair whose judge input is main's ([#3135](https://github.com/carrick-tools/carrick/issues/3135)) ([#3157](https://github.com/carrick-tools/carrick/issues/3157)) ([0690790](https://github.com/carrick-tools/carrick/commit/06907906f6db2cb65be2bf49a44ba531625cff86))
* **type-reach:** keep reach through version bumps and plan rulings ([#3126](https://github.com/carrick-tools/carrick/issues/3126), [#2568](https://github.com/carrick-tools/carrick/issues/2568)) ([#3160](https://github.com/carrick-tools/carrick/issues/3160)) ([778f59b](https://github.com/carrick-tools/carrick/commit/778f59b1b380f96ac4c3822b49d6d5666b5dfd14))


### Bug Fixes

* **engine:** a stored setup matches the legacy or the new manifest hash ([#2568](https://github.com/carrick-tools/carrick/issues/2568)) ([#3169](https://github.com/carrick-tools/carrick/issues/3169)) ([0de259a](https://github.com/carrick-tools/carrick/commit/0de259afd75ac2d02253e044a2eff33e0bbfa230))
* **sidecar:** pin each program's roots and keep an edited file's module format ([#3146](https://github.com/carrick-tools/carrick/issues/3146)) ([#3162](https://github.com/carrick-tools/carrick/issues/3162)) ([4251db7](https://github.com/carrick-tools/carrick/commit/4251db72389ea86ebd91a6b7d6a9616418e6bc24))


### Performance

* **retype:** decide "does not reach" before the rewrite for a selector-only type argument ([#3164](https://github.com/carrick-tools/carrick/issues/3164)) ([f995066](https://github.com/carrick-tools/carrick/commit/f9950663edec6cb81a34a281bce16b10555cb25e))
* **retype:** decide a deferred result's "does not reach" before the rewrite when the producer text has no top-level undefined ([#3165](https://github.com/carrick-tools/carrick/issues/3165)) ([#3168](https://github.com/carrick-tools/carrick/issues/3168)) ([b86dec2](https://github.com/carrick-tools/carrick/commit/b86dec2e66ea50648b1587f47aa952b1e59d2b1a))

## [0.3.139](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.138...carrick-v0.3.139) (2026-11-01)


### Features

* **check:** a pair whose sides no change reaches takes main's stored outcome ([#3104](https://github.com/carrick-tools/carrick/issues/3104)) ([#3129](https://github.com/carrick-tools/carrick/issues/3129)) ([f892e84](https://github.com/carrick-tools/carrick/commit/f892e8433a1e99a308dded60fb089b8a8de5fd4e))
* **check:** main's side of a PR scan takes main's stored pair outcomes ([#3127](https://github.com/carrick-tools/carrick/issues/3127)) ([#3144](https://github.com/carrick-tools/carrick/issues/3144)) ([c40cc5a](https://github.com/carrick-tools/carrick/commit/c40cc5a6a0f930dc99c71ed4cd106e9a504e2b6f))
* **scan:** a pull request scan decides which aliases its change can reach, per service ([#3102](https://github.com/carrick-tools/carrick/issues/3102)) ([#3125](https://github.com/carrick-tools/carrick/issues/3125)) ([1b5ff38](https://github.com/carrick-tools/carrick/commit/1b5ff38b6b6cf7133b585e0addcb419ba7235161))
* **scan:** a service no change reaches keeps main's types in a PR scan ([#3103](https://github.com/carrick-tools/carrick/issues/3103)) ([#3128](https://github.com/carrick-tools/carrick/issues/3128)) ([23b978a](https://github.com/carrick-tools/carrick/commit/23b978adb81bf6b9486e26c64aab26133ffc7aea))
* **scan:** ask each service's file-reader answers while the service before it is analysed ([#3131](https://github.com/carrick-tools/carrick/issues/3131)) ([#3145](https://github.com/carrick-tools/carrick/issues/3145)) ([ad7ac30](https://github.com/carrick-tools/carrick/commit/ad7ac300cb01d14004f71c25c374fafbe0d6ca4d))
* **scan:** size the analysis width from each service's stored memory peak ([#3110](https://github.com/carrick-tools/carrick/issues/3110)) ([a423f3f](https://github.com/carrick-tools/carrick/commit/a423f3f7baaacbc926e3d59af26aac375d03923b))
* **scan:** start each service's analysis once the walks it reads have ended ([#3085](https://github.com/carrick-tools/carrick/issues/3085)) ([#3136](https://github.com/carrick-tools/carrick/issues/3136)) ([59972c2](https://github.com/carrick-tools/carrick/commit/59972c211c4b2dc42123b94c935827c5aa593ee7))
* **scan:** store each service's measured memory peaks in its blob ([#3099](https://github.com/carrick-tools/carrick/issues/3099)) ([5c5d9ae](https://github.com/carrick-tools/carrick/commit/5c5d9ae8241361737e5c8d61c1799f49bcf36bea))
* **scan:** store each service's type-reach record beside its index ([#3101](https://github.com/carrick-tools/carrick/issues/3101)) ([#3111](https://github.com/carrick-tools/carrick/issues/3111)) ([e02fb43](https://github.com/carrick-tools/carrick/commit/e02fb43676ac7d6298bcb99cc92ad78defe00f89))
* **sidecar:** decide the retype's pre-rewrite abstentions in the consumer's own analysis ([#3132](https://github.com/carrick-tools/carrick/issues/3132)) ([#3138](https://github.com/carrick-tools/carrick/issues/3138)) ([1bc2956](https://github.com/carrick-tools/carrick/commit/1bc2956bf728a12414d2df01ba9fed4e08c06591))
* **sidecar:** reach_graph and reach actions, the affected-set walk with four fixes and stems ([#3100](https://github.com/carrick-tools/carrick/issues/3100)) ([#3107](https://github.com/carrick-tools/carrick/issues/3107)) ([a53f537](https://github.com/carrick-tools/carrick/commit/a53f537aa70e54357da2a659384e77d722458a4c))


### Bug Fixes

* **scan:** owner-approved wording for the type-reach warnings; document CARRICK_ANSWERS_AHEAD ([#3161](https://github.com/carrick-tools/carrick/issues/3161)) ([910c97c](https://github.com/carrick-tools/carrick/commit/910c97c6687e1881381bdfa818640dc98c4e8b4c))
* **sidecar:** one program per declaration file when naming a renamed export ([#3117](https://github.com/carrick-tools/carrick/issues/3117)) ([#3119](https://github.com/carrick-tools/carrick/issues/3119)) ([463a1ed](https://github.com/carrick-tools/carrick/commit/463a1edb15c64e9eba640429c90a941af02aad60))
* **type-reach:** a service with nothing to type reads no_types, not types_degraded ([#3156](https://github.com/carrick-tools/carrick/issues/3156)) ([836a5eb](https://github.com/carrick-tools/carrick/commit/836a5eb2705a0c952c07683cd357801683451410))


### Performance

* **capture:** run the literal backfill inside the first capture request ([#2041](https://github.com/carrick-tools/carrick/issues/2041)) ([#3142](https://github.com/carrick-tools/carrick/issues/3142)) ([18c5e9b](https://github.com/carrick-tools/carrick/commit/18c5e9b4cf1ac4fe03077e09c232b0eba3e00480))
* **retype:** split one file's calls across the pool's idle processes ([#3147](https://github.com/carrick-tools/carrick/issues/3147)) ([#3150](https://github.com/carrick-tools/carrick/issues/3150)) ([3e23881](https://github.com/carrick-tools/carrick/commit/3e2388131b04f38ab4b5b1971af73df1424aa437))
* **scope:** a .gitignore edit re-analyses only services an untracked file could move ([#3113](https://github.com/carrick-tools/carrick/issues/3113)) ([#3118](https://github.com/carrick-tools/carrick/issues/3118)) ([6cd6566](https://github.com/carrick-tools/carrick/commit/6cd656631b650d8184bf49098a5c3892c913c025))
* **scope:** a dependency-only manifest or lockfile move re-analyses only services that load a moved package ([#3121](https://github.com/carrick-tools/carrick/issues/3121)) ([fefc1f9](https://github.com/carrick-tools/carrick/commit/fefc1f973c660205338ce6dbc94887e5b806462f))
* **scope:** docs, data and same-import test edits no longer re-analyse a service ([#3120](https://github.com/carrick-tools/carrick/issues/3120)) ([e062ce6](https://github.com/carrick-tools/carrick/commit/e062ce62b6eff5bb02ea9d7b2c3e5fba8a6c01ea))
* **sidecar:** keep a tsconfig project's package.json reads across program rebuilds ([#3149](https://github.com/carrick-tools/carrick/issues/3149)) ([df6c1b7](https://github.com/carrick-tools/carrick/commit/df6c1b7f34e5091eb40315719db8536406b8b2e3))

## [0.3.138](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.137...carrick-v0.3.138) (2026-10-31)


### Features

* **engine:** log analysis width, walk-lane width and sidecar peak at info ([#3077](https://github.com/carrick-tools/carrick/issues/3077)) ([3fc2a88](https://github.com/carrick-tools/carrick/commit/3fc2a881290371486fa5ae49607d1da9b0a68fd0))
* **engine:** PR endpoint delta lists only rows the PR's diff places ([#3087](https://github.com/carrick-tools/carrick/issues/3087)) ([d43f9f1](https://github.com/carrick-tools/carrick/commit/d43f9f12265fe17655d2210c355e321fe179e0e2))


### Bug Fixes

* **engine:** PR delta compares routes by identity, not parameter spelling ([#3081](https://github.com/carrick-tools/carrick/issues/3081)) ([cd696eb](https://github.com/carrick-tools/carrick/commit/cd696eb9f41f54f39acf4ccce4e571f986b1ae3b))
* **pr:** read a partial clone's copies instead of refusing it ([#2285](https://github.com/carrick-tools/carrick/issues/2285)) ([#3096](https://github.com/carrick-tools/carrick/issues/3096)) ([f99af95](https://github.com/carrick-tools/carrick/commit/f99af9558c10cb6746e5b78b960b538c3e798719))
* **scan:** ignore CARRICK_SKIP_SIGNATURES in a run that uploads ([#3098](https://github.com/carrick-tools/carrick/issues/3098)) ([b37f515](https://github.com/carrick-tools/carrick/commit/b37f515899e90f070aed5ab640eae9f2b2b44a2d))
* **scanner:** read a handler-less table of method/path records as routes only when it declares them ([#3088](https://github.com/carrick-tools/carrick/issues/3088)) ([0694f7b](https://github.com/carrick-tools/carrick/commit/0694f7b677ea5c166d0ebb7e17ff0ed5e13b5e13)), closes [#3082](https://github.com/carrick-tools/carrick/issues/3082)

## [0.3.137](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.136...carrick-v0.3.137) (2026-10-30)


### Features

* a field set from one constructor parameter carries that parameter's origin ([#1670](https://github.com/carrick-tools/carrick/issues/1670) T3) ([#3036](https://github.com/carrick-tools/carrick/issues/3036)) ([c4dfcd2](https://github.com/carrick-tools/carrick/commit/c4dfcd26351bb5d728cc9d4544ad8454eb936dc2))
* **library:** lower type: receivers onto walked receiver ids from receiver_types (carrick[#3049](https://github.com/carrick-tools/carrick/issues/3049)) ([#3055](https://github.com/carrick-tools/carrick/issues/3055)) ([48381d3](https://github.com/carrick-tools/carrick/commit/48381d34013ec342053c40a448b4e77f34748aed))
* **local:** no-model passes read the library store, start no build, and run the fact layer ([#2907](https://github.com/carrick-tools/carrick/issues/2907)) ([#2909](https://github.com/carrick-tools/carrick/issues/2909)) ([3535b72](https://github.com/carrick-tools/carrick/commit/3535b72eba06207ad08de4609973ecc0f4dfe74f))
* origin decides a by_origin socket's side at a decided site ([#1670](https://github.com/carrick-tools/carrick/issues/1670)) ([#3034](https://github.com/carrick-tools/carrick/issues/3034)) ([548806e](https://github.com/carrick-tools/carrick/commit/548806eaa2e770b7625581d749025984f0000785))
* **scan:** a pass that carries a service uses the rows an earlier pass kept ([#3027](https://github.com/carrick-tools/carrick/issues/3027)) ([#3030](https://github.com/carrick-tools/carrick/issues/3030)) ([5921bb1](https://github.com/carrick-tools/carrick/commit/5921bb149a412ac2c5cdb9c5da6a86e0be51586d))
* **sidecar:** a handler's reply set by assignment is read from its set label (carrick[#3052](https://github.com/carrick-tools/carrick/issues/3052)) ([#3064](https://github.com/carrick-tools/carrick/issues/3064)) ([6c87287](https://github.com/carrick-tools/carrick/commit/6c872871c85dfe89b6b1cb0a1c5c5633bc31ef7a))
* **sidecar:** amendment 7 claims grammar; unjudged parts answer part_unbuilt (H1, carrick[#3045](https://github.com/carrick-tools/carrick/issues/3045)) ([#3058](https://github.com/carrick-tools/carrick/issues/3058)) ([870e2a7](https://github.com/carrick-tools/carrick/commit/870e2a7b75ab812bfea524a9e1f7781a0b9d8328))
* **sidecar:** handler-type table and the type receiver ([#2977](https://github.com/carrick-tools/carrick/issues/2977) A+B) ([#3025](https://github.com/carrick-tools/carrick/issues/3025)) ([86d19cc](https://github.com/carrick-tools/carrick/commit/86d19cca3baf565aa96469bc31326aaed0cd3fed))
* **sidecar:** handlers returning a labelled new or static reply type the reply from the label (carrick[#3053](https://github.com/carrick-tools/carrick/issues/3053)) ([#3066](https://github.com/carrick-tools/carrick/issues/3066)) ([cb39430](https://github.com/carrick-tools/carrick/commit/cb39430a82b990abccfbb4da6caa2d5a9767e2c1))
* **sidecar:** labelled sends answer send vs setter in the response-site walk ([#3024](https://github.com/carrick-tools/carrick/issues/3024)) ([4badcb2](https://github.com/carrick-tools/carrick/commit/4badcb2151b41a774a618433eeb4d49b38f74e64))
* **sidecar:** runtime emitter event names are a built-in fact the lister marks and the verifier accepts ([#3032](https://github.com/carrick-tools/carrick/issues/3032)) ([#3033](https://github.com/carrick-tools/carrick/issues/3033)) ([993c27f](https://github.com/carrick-tools/carrick/commit/993c27f2d08bf51d57ce300575206f2fc0992a78))
* **sidecar:** the lister lists receiver_types under types: true (carrick[#3051](https://github.com/carrick-tools/carrick/issues/3051)) ([#3057](https://github.com/carrick-tools/carrick/issues/3057)) ([acd368b](https://github.com/carrick-tools/carrick/commit/acd368b41db09a1e833c666088b22b3046f7f187))
* **sidecar:** the reader takes a route's reply from the returns field on its receive op (carrick[#3054](https://github.com/carrick-tools/carrick/issues/3054)) ([#3065](https://github.com/carrick-tools/carrick/issues/3065)) ([478cce7](https://github.com/carrick-tools/carrick/commit/478cce7a345c3c8b09a9d17be6d2a42626382926))
* **sidecar:** the verifier judges protocol, its method words and the path, export, literal, document and ref names (carrick[#3048](https://github.com/carrick-tools/carrick/issues/3048)) ([#3063](https://github.com/carrick-tools/carrick/issues/3063)) ([39e5b5a](https://github.com/carrick-tools/carrick/commit/39e5b5ac330cd7a3a37dc27bedf4749d520f40cb))
* **sidecar:** the verifier judges set, new and decorate forms and the returns field (carrick[#3047](https://github.com/carrick-tools/carrick/issues/3047)) ([#3062](https://github.com/carrick-tools/carrick/issues/3062)) ([de6d58e](https://github.com/carrick-tools/carrick/commit/de6d58e347d3fefde4088b145e0c3f34740872ab))
* **sidecar:** type receiver paths, R2, bases, bound by type, yields.package (carrick[#3046](https://github.com/carrick-tools/carrick/issues/3046)) ([#3061](https://github.com/carrick-tools/carrick/issues/3061)) ([96ae1f5](https://github.com/carrick-tools/carrick/commit/96ae1f58d55d5d8ce274e54dc2a48ae786e2340c))
* **types:** a pub/sub payload a site slot types takes no reader locator or symbol ([#3026](https://github.com/carrick-tools/carrick/issues/3026)) ([9c62926](https://github.com/carrick-tools/carrick/commit/9c62926569b6cbbbaa3c260aa3784c3ab33fe93d))


### Bug Fixes

* a by_origin export's stated side is never read as its side ([#3011](https://github.com/carrick-tools/carrick/issues/3011)) ([#3013](https://github.com/carrick-tools/carrick/issues/3013)) ([10d27ce](https://github.com/carrick-tools/carrick/commit/10d27ce50b874ebb256999e22fe149b2b679472b))
* a member whose helper is handed its origin is base injected, not relative ([#3029](https://github.com/carrick-tools/carrick/issues/3029)) ([9fbccb3](https://github.com/carrick-tools/carrick/commit/9fbccb31807d976b74ab35dbfe4b0500fba7fda3))
* event-bus rows and model pub/sub twins give way to every socket row ([#1670](https://github.com/carrick-tools/carrick/issues/1670) T4) ([#3014](https://github.com/carrick-tools/carrick/issues/3014)) ([89ef398](https://github.com/carrick-tools/carrick/commit/89ef398c7cf226772ddd404dacf8d8ad34a439d1))
* **install:** retry a failed frozen install once behind a runner switch and print the head of failed logs (carrick[#3069](https://github.com/carrick-tools/carrick/issues/3069)) ([#3071](https://github.com/carrick-tools/carrick/issues/3071)) ([1412d4e](https://github.com/carrick-tools/carrick/commit/1412d4ed4acac5f08b147dbea1329a381f32fafd))
* **scan:** lowercase the fallback tally's register count and add the model-only counts ([#3068](https://github.com/carrick-tools/carrick/issues/3068)) ([1178758](https://github.com/carrick-tools/carrick/commit/117875867a14ae4a5e3089409e49fbcd2b8920c6))
* **sidecar:** bound the check install and name why it stopped ([#3021](https://github.com/carrick-tools/carrick/issues/3021)) ([#3023](https://github.com/carrick-tools/carrick/issues/3023)) ([9644c30](https://github.com/carrick-tools/carrick/commit/9644c3071d57e8e05176e0a0919c6414d48c351e))


### Refactoring

* **sidecar:** delete T7, calleesProvenSerialiser (carrick[#2472](https://github.com/carrick-tools/carrick/issues/2472) C6d) ([#3019](https://github.com/carrick-tools/carrick/issues/3019)) ([a063be0](https://github.com/carrick-tools/carrick/commit/a063be01e2fbf4cf445c90414ce77434e990c607))


### Performance

* test-only file set computed once per scan ([#2786](https://github.com/carrick-tools/carrick/issues/2786) T1) ([#3028](https://github.com/carrick-tools/carrick/issues/3028)) ([a661187](https://github.com/carrick-tools/carrick/commit/a661187caf6c337a4be2bc928ca3a8896ed4c2d9))

## [0.3.136](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.135...carrick-v0.3.136) (2026-10-29)


### Features

* **discovery:** a function written as a parameter's default is read as the value ([#2813](https://github.com/carrick-tools/carrick/issues/2813) S2) ([#2869](https://github.com/carrick-tools/carrick/issues/2869)) ([6bec8a2](https://github.com/carrick-tools/carrick/commit/6bec8a24dfbefeaefe2207d7e7455c5f2307f33f))


### Bug Fixes

* a capture reads a tree as bare when a declared dependency does not resolve ([#3015](https://github.com/carrick-tools/carrick/issues/3015)) ([9f5ad1d](https://github.com/carrick-tools/carrick/commit/9f5ad1d8f8bdddcfae04bf9d7f27ecb7bb37298f))
* a site row's HTTP send payload is asked as a request body ([#3009](https://github.com/carrick-tools/carrick/issues/3009)) ([#3010](https://github.com/carrick-tools/carrick/issues/3010)) ([50b4e1e](https://github.com/carrick-tools/carrick/commit/50b4e1e3f49765e10bc3d9acd60fcf5b468afa82))
* bound the handler members one surface listing lists ([#3016](https://github.com/carrick-tools/carrick/issues/3016)) ([#3018](https://github.com/carrick-tools/carrick/issues/3018)) ([e8136c0](https://github.com/carrick-tools/carrick/commit/e8136c0eb4fd0713ca7ab74c01d667ab64f2cca6))
* check --changed names pairs it could not type-check ([#3012](https://github.com/carrick-tools/carrick/issues/3012)) ([#3017](https://github.com/carrick-tools/carrick/issues/3017)) ([8331750](https://github.com/carrick-tools/carrick/commit/83317506e006b3bf363a45e0850919e0552600a1))
* **check:** a lost model replay exits 2, and the indexed commit is fetched by hash ([#3000](https://github.com/carrick-tools/carrick/issues/3000) F1, F2) ([#3002](https://github.com/carrick-tools/carrick/issues/3002)) ([98fa1ab](https://github.com/carrick-tools/carrick/commit/98fa1abbb8e053d11a5ed4be80e1a58f3fba65c7))
* **sidecar:** a chain callback's return is never a consumer's body ([#3004](https://github.com/carrick-tools/carrick/issues/3004)) ([#3005](https://github.com/carrick-tools/carrick/issues/3005)) ([4dc9830](https://github.com/carrick-tools/carrick/commit/4dc9830e9ef65eda16bdfc6593074804c950b025))
* **sidecar:** bound the unwidened reading by work, not wall-clock time ([#2629](https://github.com/carrick-tools/carrick/issues/2629)) ([#3008](https://github.com/carrick-tools/carrick/issues/3008)) ([e8a358b](https://github.com/carrick-tools/carrick/commit/e8a358b412088b9a3e8f400a8016f315668f39c7))
* the site fold writes its call-side facts into the mount graph ([#2795](https://github.com/carrick-tools/carrick/issues/2795)) ([#2987](https://github.com/carrick-tools/carrick/issues/2987)) ([41a7be3](https://github.com/carrick-tools/carrick/commit/41a7be3df5cc83f09291a45ff24ba6c49cd89c3a))


## [0.3.135](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.134...carrick-v0.3.135) (2026-10-28)


### Features

* **discovery:** list a walk that passed a package the store has not answered ([#2813](https://github.com/carrick-tools/carrick/issues/2813) S1) ([#2967](https://github.com/carrick-tools/carrick/issues/2967)) ([a65fe41](https://github.com/carrick-tools/carrick/commit/a65fe4120c1f2b4ea890833c588f173482fef83c))
* **receiver-trace:** routes registered on the object a scope member returns ([#1678](https://github.com/carrick-tools/carrick/issues/1678) slice A) ([#2976](https://github.com/carrick-tools/carrick/issues/2976)) ([cac3c5b](https://github.com/carrick-tools/carrick/commit/cac3c5b751b2623110548b258a5157bf023d6dd7))
* **scanner:** result labels reach the scan and the consumer response request ([#2819](https://github.com/carrick-tools/carrick/issues/2819)) ([#2974](https://github.com/carrick-tools/carrick/issues/2974)) ([b21db36](https://github.com/carrick-tools/carrick/commit/b21db36665bcb8d105bc09967cb665ec0db9770e))
* **sidecar:** list the object a scope member returns as scope_receiver ([#2774](https://github.com/carrick-tools/carrick/issues/2774) T1) ([#2978](https://github.com/carrick-tools/carrick/issues/2978)) ([cbe0048](https://github.com/carrick-tools/carrick/commit/cbe00483f24abfe96cdfc7ec590d88231ddb1199))


### Bug Fixes

* **handler_span:** a named handler that encloses its registration is read as inline ([#2973](https://github.com/carrick-tools/carrick/issues/2973)) ([2a821cf](https://github.com/carrick-tools/carrick/commit/2a821cf425aedcd60e7926cb2bd315522775c9bd)), closes [#2824](https://github.com/carrick-tools/carrick/issues/2824)
* **sidecar:** a stub never names a module by a machine path ([#2969](https://github.com/carrick-tools/carrick/issues/2969)) ([c8338e0](https://github.com/carrick-tools/carrick/commit/c8338e02a7f8210c077b352a204e29ad39ee6c80)), closes [#2943](https://github.com/carrick-tools/carrick/issues/2943)
* **sidecar:** a wrong request member drops only the request, not the route op ([#2981](https://github.com/carrick-tools/carrick/issues/2981)) ([23fd503](https://github.com/carrick-tools/carrick/commit/23fd50329858b4304b849c53f0bf44c4f4ff6da8)), closes [#2968](https://github.com/carrick-tools/carrick/issues/2968)
* **sidecar:** list handler members and result candidates only on request ([#2971](https://github.com/carrick-tools/carrick/issues/2971)) ([9824798](https://github.com/carrick-tools/carrick/commit/9824798cd3ed0685a6076e02876d935d98031549)), closes [#2966](https://github.com/carrick-tools/carrick/issues/2966)


### Performance

* **sidecar:** print each type once and keep handler members across a package's specifiers ([#2977](https://github.com/carrick-tools/carrick/issues/2977)) ([#2986](https://github.com/carrick-tools/carrick/issues/2986)) ([08bb865](https://github.com/carrick-tools/carrick/commit/08bb86573fa8f985141482b2191fceafb0dc1c0b))

## [0.3.134](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.133...carrick-v0.3.134) (2026-10-27)


### Features

* **local:** move the hosted index forward along HEAD's history ([#2945](https://github.com/carrick-tools/carrick/issues/2945)) ([f8c13c0](https://github.com/carrick-tools/carrick/commit/f8c13c0e5e4b4c84af123c47b4c42c62a3162e28))
* **sidecar:** lister lists result candidates, verifier judges a result claim ([#2817](https://github.com/carrick-tools/carrick/issues/2817)) ([#2858](https://github.com/carrick-tools/carrick/issues/2858)) ([dd79b31](https://github.com/carrick-tools/carrick/commit/dd79b31a10cabf0c1e84a7adad6894f975fcc619))
* **sidecar:** type capture reads a labelled call's result (T3, [#2818](https://github.com/carrick-tools/carrick/issues/2818)) ([#2859](https://github.com/carrick-tools/carrick/issues/2859)) ([d15e72c](https://github.com/carrick-tools/carrick/commit/d15e72cdbaceb174a85dc3feec376ae55fa0e50a))


### Bug Fixes

* **call-through:** read a hook's callbacks apart and the call a promise method is read off ([#2871](https://github.com/carrick-tools/carrick/issues/2871)) ([5feeaa0](https://github.com/carrick-tools/carrick/commit/5feeaa0a8617cca1ade73957f8de8c36d47376c2))
* **capture:** a line-only body request takes the unknown placeholder, not an infer anchor ([#2727](https://github.com/carrick-tools/carrick/issues/2727)) ([#2877](https://github.com/carrick-tools/carrick/issues/2877)) ([ab81d61](https://github.com/carrick-tools/carrick/commit/ab81d6188927271c6421a6f1edd0e8ea44d22bd1))
* **capture:** name a renamed re-export by the name the entry exports ([#2672](https://github.com/carrick-tools/carrick/issues/2672)) ([#2864](https://github.com/carrick-tools/carrick/issues/2864)) ([ce405c6](https://github.com/carrick-tools/carrick/commit/ce405c6e0f34bdd6d259939602ef82151f19cf5e))
* **change-scope:** the reach walk reads type-position imports ([#2952](https://github.com/carrick-tools/carrick/issues/2952)) ([fe2b5c5](https://github.com/carrick-tools/carrick/commit/fe2b5c5ecc053ec4a4df1a3ad45885889e690818))
* **check:** --changed with no merge base exits 2 and names the fix ([#2892](https://github.com/carrick-tools/carrick/issues/2892)) ([7a4d741](https://github.com/carrick-tools/carrick/commit/7a4d74143cf40f17441b20d2ad76d3eabeff86e4))
* **check:** a file the work did not touch never adds to the summary line ([#2921](https://github.com/carrick-tools/carrick/issues/2921)) ([4cd91f4](https://github.com/carrick-tools/carrick/commit/4cd91f4e16378f02687cac66e5aeb721b6e7b1bb))
* **check:** an index another scanner build wrote cannot date a row as new ([#2911](https://github.com/carrick-tools/carrick/issues/2911)) ([#2913](https://github.com/carrick-tools/carrick/issues/2913)) ([299bed6](https://github.com/carrick-tools/carrick/commit/299bed686bc0f3275c650a6d93b94b34d0f51392))
* **check:** carry an edited file's model rows onto its unchanged lines ([#2894](https://github.com/carrick-tools/carrick/issues/2894)) ([#2902](https://github.com/carrick-tools/carrick/issues/2902)) ([733a302](https://github.com/carrick-tools/carrick/commit/733a302f528ebadc5cab573631d3a957a368b4a8))
* **check:** count unlisted problems by why they do not fail ([#2918](https://github.com/carrick-tools/carrick/issues/2918)) ([0aa4955](https://github.com/carrick-tools/carrick/commit/0aa495530a530dacfb423cb5f2c9671547e8d5b5))
* **check:** key the already-indexed test by dispatch case ([#2955](https://github.com/carrick-tools/carrick/issues/2955)) ([7f72aae](https://github.com/carrick-tools/carrick/commit/7f72aaea974034245a769b9432923c76fd79fce9))
* **check:** name the services in progress on the still-working line ([#2944](https://github.com/carrick-tools/carrick/issues/2944)) ([e25e6e6](https://github.com/carrick-tools/carrick/commit/e25e6e6e0d6e93d8d0d139cec86def6e48e7f29d)), closes [#2927](https://github.com/carrick-tools/carrick/issues/2927)
* **check:** say what `check --changed` is doing on stderr while it works ([#2922](https://github.com/carrick-tools/carrick/issues/2922)) ([d844294](https://github.com/carrick-tools/carrick/commit/d8442946dda325bd56112d2b7f25e0f595296449))
* **check:** the change listing ignores a capture's surface entry ([#2942](https://github.com/carrick-tools/carrick/issues/2942)) ([765c8c1](https://github.com/carrick-tools/carrick/commit/765c8c12306512438afa1928cf0a0242e5cae2e8))
* **engine:** fold documentation onto a row added at the join point, keep its manifest entries ([#2742](https://github.com/carrick-tools/carrick/issues/2742)) ([#2870](https://github.com/carrick-tools/carrick/issues/2870)) ([e8a8f07](https://github.com/carrick-tools/carrick/commit/e8a8f0764d7cc026ce131e632730ffb348c69967))
* **hook:** an edit is told only what it needs to act on ([#2919](https://github.com/carrick-tools/carrick/issues/2919)) ([ee3e804](https://github.com/carrick-tools/carrick/commit/ee3e804b5c9be80221c2bde1e0a36fc7677d8d57))
* **hook:** ask for carrick check --changed at Stop after unchecked edits ([#2934](https://github.com/carrick-tools/carrick/issues/2934)) ([d8f4b0f](https://github.com/carrick-tools/carrick/commit/d8f4b0fa6d621dc68a04b5760d09679350a31922))
* **hook:** quieter Stop and noted lines, say the check takes minutes ([#2941](https://github.com/carrick-tools/carrick/issues/2941)) ([5e92c53](https://github.com/carrick-tools/carrick/commit/5e92c5336cfce5bb471b8496f8b30dcafcf8c9a3))
* **hook:** reuse line skips test files, keys nested worktrees, and is short ([#2946](https://github.com/carrick-tools/carrick/issues/2946)) ([927cbbf](https://github.com/carrick-tools/carrick/commit/927cbbfbdaa270d951b22865e3f99da51daaaeff))
* **hook:** session start drops "candidates waiting" on a hosted-index service and tells the agent to run carrick check --changed ([#2888](https://github.com/carrick-tools/carrick/issues/2888)) ([deaa371](https://github.com/carrick-tools/carrick/commit/deaa3711a3c3cf632ccf9b369e55c74c29116f7c))
* **hook:** shorten hook lines and drop the Stop hook's check line ([#2959](https://github.com/carrick-tools/carrick/issues/2959)) ([9c7f59f](https://github.com/carrick-tools/carrick/commit/9c7f59fe414472d7a66e865f3c3611235c19f9a7))
* **init:** do not warn about missing types for repos read in from the hosted index ([#2861](https://github.com/carrick-tools/carrick/issues/2861)) ([f2419a6](https://github.com/carrick-tools/carrick/commit/f2419a6eb570512a06dba5bc435e1567b01b1b77)), closes [#2839](https://github.com/carrick-tools/carrick/issues/2839)
* **init:** write no task skill through a linked skills folder ([#2940](https://github.com/carrick-tools/carrick/issues/2940)) ([f748390](https://github.com/carrick-tools/carrick/commit/f74839001a57c93b4f2cf28fc6fba5c742ee033a))
* **local:** check --changed carries only the services the checkout declares ([#2860](https://github.com/carrick-tools/carrick/issues/2860)) ([dc202d9](https://github.com/carrick-tools/carrick/commit/dc202d969d4373b71fff0edfb0d4ed171797daee)), closes [#2846](https://github.com/carrick-tools/carrick/issues/2846)
* **recheck:** reuse record counts only named functions in files the scan reads ([#2889](https://github.com/carrick-tools/carrick/issues/2889)) ([1eb1e53](https://github.com/carrick-tools/carrick/commit/1eb1e53f8ce46810a7f41036970de72fbeaea717))
* **request-summary:** a call that reaches several operations is a lead, not the first branch ([#2816](https://github.com/carrick-tools/carrick/issues/2816)) ([#2875](https://github.com/carrick-tools/carrick/issues/2875)) ([148beec](https://github.com/carrick-tools/carrick/commit/148beece8faeaf8804ec11401abec79e78c5ca4b))
* **request-summary:** a method in an options bag sets its own key, not every key ([#2741](https://github.com/carrick-tools/carrick/issues/2741)) ([#2872](https://github.com/carrick-tools/carrick/issues/2872)) ([386786f](https://github.com/carrick-tools/carrick/commit/386786f6817b4429ecbb1ceab99f097fda9f2f63))
* **shutdown:** end type sidecars and re-scans when a signal ends carrick ([#2923](https://github.com/carrick-tools/carrick/issues/2923)) ([c7f789f](https://github.com/carrick-tools/carrick/commit/c7f789f77d581626f0eaed3698f88ea464c59967))
* **sidecar:** a locator in another route's handler is dropped, the row is read by its own line ([#2824](https://github.com/carrick-tools/carrick/issues/2824)) ([#2865](https://github.com/carrick-tools/carrick/issues/2865)) ([dce88d2](https://github.com/carrick-tools/carrick/commit/dce88d22ef710277675e97b8b01b9ecdaad1c094))
* **sidecar:** function_return follows the registration at a builder-call export ([#807](https://github.com/carrick-tools/carrick/issues/807)) ([#2866](https://github.com/carrick-tools/carrick/issues/2866)) ([9b56d27](https://github.com/carrick-tools/carrick/commit/9b56d2797c642f82b6d90c53bf821e79b2cbf8f6))
* **sidecar:** program-assembly diagnostics never taint an unwidened reading ([#2898](https://github.com/carrick-tools/carrick/issues/2898)) ([#2901](https://github.com/carrick-tools/carrick/issues/2901)) ([5aaf4e7](https://github.com/carrick-tools/carrick/commit/5aaf4e75d579b617a69dc8a80f5b1b611bd67ad0))
* **site-rows:** a handler table's keys each find their own site ([#2730](https://github.com/carrick-tools/carrick/issues/2730)) ([#2876](https://github.com/carrick-tools/carrick/issues/2876)) ([fb303fa](https://github.com/carrick-tools/carrick/commit/fb303fa71b3b6d140ef29f89eb12f1a72201a8cf))
* **status:** counts agree with their noun, reasons in words, times local ([#2925](https://github.com/carrick-tools/carrick/issues/2925)) ([bb709e0](https://github.com/carrick-tools/carrick/commit/bb709e0446ba344ebd8195b1123a67e8249167b4))
* **summaries:** withdraw rows made by a call the store labels a server framework ([#2747](https://github.com/carrick-tools/carrick/issues/2747)) ([#2867](https://github.com/carrick-tools/carrick/issues/2867)) ([fd36978](https://github.com/carrick-tools/carrick/commit/fd369785e5fb5325023111851a60f1d1336abac2))


### Performance

* **change-scope:** read each file once across the services' closure walks ([#2930](https://github.com/carrick-tools/carrick/issues/2930)) ([7ee2cf1](https://github.com/carrick-tools/carrick/commit/7ee2cf14438c11435bb6e5eae78c70efc27da3df))
* **check:** judge identical stubs and pairs once per check --changed ([#2920](https://github.com/carrick-tools/carrick/issues/2920)) ([760a052](https://github.com/carrick-tools/carrick/commit/760a05226afdafe91206d4fef61f482c6e34f7b8))
* **file-finder:** look up an entry's checkout once per directory ([#2929](https://github.com/carrick-tools/carrick/issues/2929)) ([52ec3e2](https://github.com/carrick-tools/carrick/commit/52ec3e23e078c25e8f80b8b60b8755db3bb5c72e))
* **import-bindings:** resolve each barrel hop once per resolver ([#2891](https://github.com/carrick-tools/carrick/issues/2891)) ([27b62f1](https://github.com/carrick-tools/carrick/commit/27b62f1d8cbc071dab1c141bb7228649bd4d9a53)), closes [#2885](https://github.com/carrick-tools/carrick/issues/2885)
* **judge:** run the compat judge on TypeScript 7's native compiler ([#2951](https://github.com/carrick-tools/carrick/issues/2951)) ([c351ca5](https://github.com/carrick-tools/carrick/commit/c351ca5234e24e8e456742b0b4f51c4022a436b6))
* **scan:** hold fewer copies of the index blobs across a check --changed re-scan ([#2950](https://github.com/carrick-tools/carrick/issues/2950)) ([4befe63](https://github.com/carrick-tools/carrick/commit/4befe637eed6904f9693751a49805d258aa4e725))
* **sidecar:** keep each service's infer answer and serve it while its program is unchanged ([#2843](https://github.com/carrick-tools/carrick/issues/2843)) ([#2878](https://github.com/carrick-tools/carrick/issues/2878)) ([b338b2e](https://github.com/carrick-tools/carrick/commit/b338b2e2829e0a6265e9f18d99e6132405cf5db0))
* **sidecar:** walk each file once for the infer locators ([#2947](https://github.com/carrick-tools/carrick/issues/2947)) ([43195f0](https://github.com/carrick-tools/carrick/commit/43195f0a2bf8f2e141479ddbabe0d67b6df966c2)), closes [#1935](https://github.com/carrick-tools/carrick/issues/1935)

## [0.3.133](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.132...carrick-v0.3.133) (2026-10-26)


### Features

* **init:** Codex session-start hook and a trust line true on every surface ([#2852](https://github.com/carrick-tools/carrick/issues/2852)) ([bdbc7a4](https://github.com/carrick-tools/carrick/commit/bdbc7a4717d1894c57751bc2c78c27c73f8725f5))
* **init:** write a Carrick check section into AGENTS.md ([#2831](https://github.com/carrick-tools/carrick/issues/2831)) ([ca0fed2](https://github.com/carrick-tools/carrick/commit/ca0fed2a165dba9f975e57b303646d158b1a0b0b)), closes [#2828](https://github.com/carrick-tools/carrick/issues/2828)


### Bug Fixes

* **check:** exit 2 when a check covered none of the files it was asked about ([#2853](https://github.com/carrick-tools/carrick/issues/2853)) ([0fe08d0](https://github.com/carrick-tools/carrick/commit/0fe08d05d8119d31cfc81c163b26ead36957cd54)), closes [#2850](https://github.com/carrick-tools/carrick/issues/2850)
* **init:** replace the scaffold's session-start entry so a session gets one session-start message; its prompt reminder and search nudge stay ([#2855](https://github.com/carrick-tools/carrick/issues/2855)) ([f959666](https://github.com/carrick-tools/carrick/commit/f959666682c0260e9548f546cde1df80d6c2ab52))
* **local:** after-edit hook skips a re-check known not to fit, one call per patch ([#2857](https://github.com/carrick-tools/carrick/issues/2857)) ([8fc1829](https://github.com/carrick-tools/carrick/commit/8fc182981c8e0b893857acc357c36a9263d0f759))
* **local:** name an edit's new functions without waiting on the re-scan ([#2849](https://github.com/carrick-tools/carrick/issues/2849)) ([#2856](https://github.com/carrick-tools/carrick/issues/2856)) ([84b3c52](https://github.com/carrick-tools/carrick/commit/84b3c522910e7f1f0951b83007c5a660f06c2f27))

## [0.3.132](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.131...carrick-v0.3.132) (2026-10-26)


### Features

* **local:** carrick check --changed checks every changed file in one pass ([#2825](https://github.com/carrick-tools/carrick/issues/2825)) ([3042be1](https://github.com/carrick-tools/carrick/commit/3042be1df494874c169c82739c1e47d4e5f6e811))
* **local:** carrick check takes several files, and --changed lists only facts ([#2827](https://github.com/carrick-tools/carrick/issues/2827)) ([#2834](https://github.com/carrick-tools/carrick/issues/2834)) ([37334d6](https://github.com/carrick-tools/carrick/commit/37334d6aff3cb1d195e49cbbf2036c38820d4eb0))


### Bug Fixes

* **call_through:** a call on a factory's value reaches the request the compiler's call row names ([#2822](https://github.com/carrick-tools/carrick/issues/2822), [#2823](https://github.com/carrick-tools/carrick/issues/2823)) ([#2830](https://github.com/carrick-tools/carrick/issues/2830)) ([132eeeb](https://github.com/carrick-tools/carrick/commit/132eeebe48e36fedc62f3c7ab3c8bf2978ae0728))
* **local:** check --changed fails only on new facts, scans changed services only ([#2838](https://github.com/carrick-tools/carrick/issues/2838)) ([c0d5572](https://github.com/carrick-tools/carrick/commit/c0d5572076dc3b7943f6c8bde27e21f5f0df6a39))
* **local:** hosted rows replay under the cloud's service slug; a current checkout is read in without a re-read ([#2841](https://github.com/carrick-tools/carrick/issues/2841)) ([a208d66](https://github.com/carrick-tools/carrick/commit/a208d66a36c0bae86ba541d7c4398f60d521585f))
* **local:** refresh re-reads only the services an edit moved, and carries the rest from the hosted index ([#2845](https://github.com/carrick-tools/carrick/issues/2845)) ([7813f60](https://github.com/carrick-tools/carrick/commit/7813f60a63606ca491ae18acc404bfbb0e223a5a))
* **scope:** skip services the change did not touch on unbuilt checkouts and init-dirty indexes ([#2842](https://github.com/carrick-tools/carrick/issues/2842)) ([280bd1d](https://github.com/carrick-tools/carrick/commit/280bd1d8d0ebb5b6d26f83818ca9b66c13e7600f))
* **sidecar:** absent body is compatible only where the receiver's handler tolerates it ([#2815](https://github.com/carrick-tools/carrick/issues/2815)) ([c957a76](https://github.com/carrick-tools/carrick/commit/c957a7658cb7d5807208cb7f16988da54bbb9adb))


### Performance

* **local:** re-scan the services a change reaches side by side ([#2844](https://github.com/carrick-tools/carrick/issues/2844)) ([bc6d99d](https://github.com/carrick-tools/carrick/commit/bc6d99d4d3260a13bb0bc593e216a3b56278330b))

## [0.3.131](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.130...carrick-v0.3.131) (2026-10-25)


### Features

* **call-through:** a corrected row keeps its consumer type when the chain hands back the request's body ([#2377](https://github.com/carrick-tools/carrick/issues/2377) slice 1) ([#2806](https://github.com/carrick-tools/carrick/issues/2806)) ([213fa9d](https://github.com/carrick-tools/carrick/commit/213fa9d7ad2f0d77d4117ed5a483a768447be937))
* **decided-sites:** a request a sibling service decides is a site at this service's call ([#2618](https://github.com/carrick-tools/carrick/issues/2618) slice 2) ([#2780](https://github.com/carrick-tools/carrick/issues/2780)) ([f9a46a9](https://github.com/carrick-tools/carrick/commit/f9a46a9238ab44d8f45b65bf4fd3669f335bf399))
* **discovery:** follow a function a factory declares and returns through a bound fetch ([#2432](https://github.com/carrick-tools/carrick/issues/2432) A2) ([#2782](https://github.com/carrick-tools/carrick/issues/2782)) ([386f716](https://github.com/carrick-tools/carrick/commit/386f7164b0da070eab54da701752ce3a269fe918))
* **discovery:** walk a function a library call runs ([#2634](https://github.com/carrick-tools/carrick/issues/2634) slice 2) ([#2778](https://github.com/carrick-tools/carrick/issues/2778)) ([6724e32](https://github.com/carrick-tools/carrick/commit/6724e32c1aa4c010214aa19157655aca1c17a6ef))
* **engine:** the scan reads the services a service calls into ([#2618](https://github.com/carrick-tools/carrick/issues/2618) slice 3) ([#2787](https://github.com/carrick-tools/carrick/issues/2787)) ([d702edc](https://github.com/carrick-tools/carrick/commit/d702edc17b73d25be3ace038c4a3e037684d08b6))
* **scanner:** a call straight into another service's function states the request it reaches ([#2773](https://github.com/carrick-tools/carrick/issues/2773)) ([#2785](https://github.com/carrick-tools/carrick/issues/2785)) ([8711263](https://github.com/carrick-tools/carrick/commit/8711263df4088dbb86768bb52fc8f302cea5a63c))


### Bug Fixes

* **discovery:** read a class its service never constructs through its constructor ([#2811](https://github.com/carrick-tools/carrick/issues/2811)) ([1c59c84](https://github.com/carrick-tools/carrick/commit/1c59c8439b02f068312e45107a839f15e04b7657))
* **fact-files:** withdraw reader rows at calls into a GraphQL client ([#2763](https://github.com/carrick-tools/carrick/issues/2763)) ([#2777](https://github.com/carrick-tools/carrick/issues/2777)) ([1b3752d](https://github.com/carrick-tools/carrick/commit/1b3752d5b8d11f4e30d03bf89499a127f00df5a9))
* **scanner:** a request in an exported object-literal member folds its callers' rows ([#2793](https://github.com/carrick-tools/carrick/issues/2793)) ([#2799](https://github.com/carrick-tools/carrick/issues/2799)) ([a2bef17](https://github.com/carrick-tools/carrick/commit/a2bef1725671d9e91bc2d763b563e5a82ad5a064))
* **sidecar:** a consumer that reads no response body is compatible, with a note ([#2807](https://github.com/carrick-tools/carrick/issues/2807)) ([69c775f](https://github.com/carrick-tools/carrick/commit/69c775f3d7725572fdbb6ed7a407cfd9bafdeeff))
* **sidecar:** an elided payload locator binds the node it opens, never one member ([#2802](https://github.com/carrick-tools/carrick/issues/2802)) ([#2803](https://github.com/carrick-tools/carrick/issues/2803)) ([fd9fba0](https://github.com/carrick-tools/carrick/commit/fd9fba0420f157de01664f3bd56d60014b76a1fb))
* **sidecar:** retype abstains where writing one type argument turns off inference of the callee's others ([#2800](https://github.com/carrick-tools/carrick/issues/2800)) ([#2801](https://github.com/carrick-tools/carrick/issues/2801)) ([ed3d7a4](https://github.com/carrick-tools/carrick/commit/ed3d7a43f5c4bbc04e60869d75c779b07eaf5cf5))
* **site:** a caller row that misreads a fact its callee states folds onto it ([#2704](https://github.com/carrick-tools/carrick/issues/2704)) ([#2791](https://github.com/carrick-tools/carrick/issues/2791)) ([10e3945](https://github.com/carrick-tools/carrick/commit/10e394557ba0d8673b3ae9d640bfc011c73822aa))


### Refactoring

* **scan:** delete the wrapper passes C8 folds, C9, C10, C12 ([#2440](https://github.com/carrick-tools/carrick/issues/2440) batch B) ([#2680](https://github.com/carrick-tools/carrick/issues/2680)) ([b9f49db](https://github.com/carrick-tools/carrick/commit/b9f49db15af8e8ceafdaa05b2f3619c958a07f28))

## [0.3.130](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.129...carrick-v0.3.130) (2026-10-24)


### Features

* **check:** a request pair decided over no body is judged without a probe ([#2674](https://github.com/carrick-tools/carrick/issues/2674) piece 1) ([#2767](https://github.com/carrick-tools/carrick/issues/2767)) ([802c4cf](https://github.com/carrick-tools/carrick/commit/802c4cf721e0e83e253aa6051bde7a36468dcbae))
* **routes:** a file route's compared methods come from the guard IR ([#2740](https://github.com/carrick-tools/carrick/issues/2740)) ([#2758](https://github.com/carrick-tools/carrick/issues/2758)) ([f381d31](https://github.com/carrick-tools/carrick/commit/f381d31f1cb7b8a31392e84795f98849496b3ae1))
* **scanner:** the receiver trace ignores router mounts made in files only tests import ([#2775](https://github.com/carrick-tools/carrick/issues/2775) slice A) ([#2781](https://github.com/carrick-tools/carrick/issues/2781)) ([ffce80f](https://github.com/carrick-tools/carrick/commit/ffce80fec1c9548fd40eb406a2a54adea5050b65))
* **sidecar:** request_config infer kind ([#2674](https://github.com/carrick-tools/carrick/issues/2674) P3-1a sidecar case) ([#2765](https://github.com/carrick-tools/carrick/issues/2765)) ([2eeec71](https://github.com/carrick-tools/carrick/commit/2eeec71e86824839fe628e73b688ab02c4f8b73b))
* **site-payloads:** carry request options through spread/rest and decide no body ([#2674](https://github.com/carrick-tools/carrick/issues/2674) P3-1a) ([#2766](https://github.com/carrick-tools/carrick/issues/2766)) ([10b07e7](https://github.com/carrick-tools/carrick/commit/10b07e7d9d467b87d057f601fbcd271020277322))
* **trace:** procedure routes take their key paths ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R6c) ([#2760](https://github.com/carrick-tools/carrick/issues/2760)) ([8fa330d](https://github.com/carrick-tools/carrick/commit/8fa330d48a9ec4ffe761fa96f8413109e3ef4daa))


### Bug Fixes

* **call_through:** list call flows in source order so side_calls are stable ([#2759](https://github.com/carrick-tools/carrick/issues/2759)) ([#2770](https://github.com/carrick-tools/carrick/issues/2770)) ([cee9155](https://github.com/carrick-tools/carrick/commit/cee91559e290392bf1e048df8c1a43507d249aa1))
* **dispatch:** count below-band dispatch rows apart from model rows ([#2693](https://github.com/carrick-tools/carrick/issues/2693)) ([#2771](https://github.com/carrick-tools/carrick/issues/2771)) ([4cb9cf9](https://github.com/carrick-tools/carrick/commit/4cb9cf9c756dc9bb73293c769956e44d9e56af75))
* **scan:** a request inside a handed callback reads keyed slots through the enclosing helper's parameter ([#2783](https://github.com/carrick-tools/carrick/issues/2783)) ([efac225](https://github.com/carrick-tools/carrick/commit/efac225730e4cc057f953639f6b2bf3d0b8c4864))
* **sidecar:** a body read in a catch clause is not the call's response type ([#2756](https://github.com/carrick-tools/carrick/issues/2756)) ([#2764](https://github.com/carrick-tools/carrick/issues/2764)) ([3aae639](https://github.com/carrick-tools/carrick/commit/3aae639f47716592cb357b768bdbb87410517109))
* **sidecar:** read a config spread before deciding no body ([#2762](https://github.com/carrick-tools/carrick/issues/2762)) ([#2769](https://github.com/carrick-tools/carrick/issues/2769)) ([db565e4](https://github.com/carrick-tools/carrick/commit/db565e49bba29f2bd4bf65c94b961fa91db299ad))


### Refactoring

* **join:** delete the route-literal witness ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R7 D2) ([#2717](https://github.com/carrick-tools/carrick/issues/2717)) ([6d2f8c9](https://github.com/carrick-tools/carrick/commit/6d2f8c91d557cbf27c3599080790efa9e223c32a))
* **routes:** delete the request-method guard collector ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R7 D3) ([#2718](https://github.com/carrick-tools/carrick/issues/2718)) ([3a86063](https://github.com/carrick-tools/carrick/commit/3a860631dd56b29f5207269ef9d9a05ce959119d))
* **scanner:** delete Signal 4b (C1), the request-helper register signal ([#2440](https://github.com/carrick-tools/carrick/issues/2440)) ([#2678](https://github.com/carrick-tools/carrick/issues/2678)) ([fa7036c](https://github.com/carrick-tools/carrick/commit/fa7036c7d5f5bda6fec87d9988aa2beab225c807))
* **scanner:** delete the typed-receiver route arm ([#2441](https://github.com/carrick-tools/carrick/issues/2441) D1) ([#2768](https://github.com/carrick-tools/carrick/issues/2768)) ([bab8fdf](https://github.com/carrick-tools/carrick/commit/bab8fdf227e3d4afabf2426cce6adbcd4edd9e3f))

## [0.3.129](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.128...carrick-v0.3.129) (2026-10-24)


### Features

* **trace:** a carried service stores and brings its route boundaries ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R5c) ([#2752](https://github.com/carrick-tools/carrick/issues/2752)) ([0e12915](https://github.com/carrick-tools/carrick/commit/0e12915d5daf1ee726f1d2c3060f50d22e067b64))
* **trace:** a documentation row folds onto the handler row another service composed ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R5d) ([#2750](https://github.com/carrick-tools/carrick/issues/2750)) ([958356c](https://github.com/carrick-tools/carrick/commit/958356cd8fadef208fdd9a0b060156bd0fbfd571))


### Bug Fixes

* **trace:** a function that calls itself with a longer value ends the instance walk ([#2748](https://github.com/carrick-tools/carrick/issues/2748)) ([#2757](https://github.com/carrick-tools/carrick/issues/2757)) ([23639bf](https://github.com/carrick-tools/carrick/commit/23639bfefd666b41abff9d5e8e310c50b1a1dffb))

## [0.3.128](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.127...carrick-v0.3.128) (2026-10-24)


### Features

* **call_through:** a call into the service's own client states the request it reaches with no model row ([#1146](https://github.com/carrick-tools/carrick/issues/1146) C4 at the leaf) ([#2698](https://github.com/carrick-tools/carrick/issues/2698)) ([a956385](https://github.com/carrick-tools/carrick/commit/a9563855ec1e4b8a39bc69cbce5da6710b40e721))
* read the bodies a route handler's parameters state ([#2674](https://github.com/carrick-tools/carrick/issues/2674) S1+S2) ([#2707](https://github.com/carrick-tools/carrick/issues/2707)) ([22761ea](https://github.com/carrick-tools/carrick/commit/22761ea9c996b8f589f9062c77ff57fd9dd40c2c))
* **sidecar:** procedure-router label fields in the verifier and the scanner's reader ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R6a) ([#2722](https://github.com/carrick-tools/carrick/issues/2722)) ([6d6fd89](https://github.com/carrick-tools/carrick/commit/6d6fd89d9bbf03c2befb57cb92e294404372d1a4))
* **sidecar:** RequestAt.body and handler-parameter members in the lister ([#2674](https://github.com/carrick-tools/carrick/issues/2674) S3) ([#2721](https://github.com/carrick-tools/carrick/issues/2721)) ([4e8294c](https://github.com/carrick-tools/carrick/commit/4e8294cadd253be0be7a19e6acebb22daa77f564))
* **summaries:** read a class's fields through its constructions across the service ([#2452](https://github.com/carrick-tools/carrick/issues/2452) slice 2) ([#2649](https://github.com/carrick-tools/carrick/issues/2649)) ([3df82f1](https://github.com/carrick-tools/carrick/commit/3df82f123e967c2ebd6abe5ef177d9804d8284ee))
* **trace:** an instance handed to a call no verified mount reads is not the top ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R3 S0) ([#2666](https://github.com/carrick-tools/carrick/issues/2666)) ([6cfc346](https://github.com/carrick-tools/carrick/commit/6cfc346cef395ffe72e38e18e9fb698541bdc0fe))
* **trace:** each service records where its route chains leave it ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R5a) ([#2709](https://github.com/carrick-tools/carrick/issues/2709)) ([7ffe896](https://github.com/carrick-tools/carrick/commit/7ffe8967e53dbae5c698280fdefbcd5cade76bdc))
* **trace:** routes the receiver trace serves at a full path go into the mount graph ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R3 S1) ([#2687](https://github.com/carrick-tools/carrick/issues/2687)) ([72dec59](https://github.com/carrick-tools/carrick/commit/72dec59bd503ca02235839d8a7521fbfa91408c8))
* **trace:** routes whose chains cross services are written at the join point ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R5b) ([#2734](https://github.com/carrick-tools/carrick/issues/2734)) ([c290a5b](https://github.com/carrick-tools/carrick/commit/c290a5b5ad96a3abf7facac51d4020bc9875a0a1))


### Bug Fixes

* **discovery:** an options key no spread can set reads as absent, not unread (carrick[#2474](https://github.com/carrick-tools/carrick/issues/2474) R5e) ([#2708](https://github.com/carrick-tools/carrick/issues/2708)) ([29f809c](https://github.com/carrick-tools/carrick/commit/29f809cf7cff37e5f4b5fc751a2a575f4845c65b))
* **dispatch:** method only from the request's method member; fold takes its own key ([#2693](https://github.com/carrick-tools/carrick/issues/2693)) ([#2705](https://github.com/carrick-tools/carrick/issues/2705)) ([3a3eb3f](https://github.com/carrick-tools/carrick/commit/3a3eb3fe8e5890e186e6672da7e65e0c610dc294))
* **fact-files:** a route registration is not a request member ([#2745](https://github.com/carrick-tools/carrick/issues/2745)) ([#2746](https://github.com/carrick-tools/carrick/issues/2746)) ([bff4192](https://github.com/carrick-tools/carrick/commit/bff4192470b4b0d9e30c7958026942c345c63862))
* **fact-files:** the first answer names answered only the packages this service asked ([#2725](https://github.com/carrick-tools/carrick/issues/2725)) ([#2737](https://github.com/carrick-tools/carrick/issues/2737)) ([d0aa413](https://github.com/carrick-tools/carrick/commit/d0aa41308e2511ba683e9e7da5a9679d8a1974ca))
* **scanner:** ask the type layer for a no-payload route by its registration line ([#2719](https://github.com/carrick-tools/carrick/issues/2719)) ([#2728](https://github.com/carrick-tools/carrick/issues/2728)) ([1cd1cce](https://github.com/carrick-tools/carrick/commit/1cd1cce579cb7f3d5ac3a72ace76551f96e89614))
* **sidecar:** a consumer reads the body, never the client's response object ([#2714](https://github.com/carrick-tools/carrick/issues/2714)) ([#2738](https://github.com/carrick-tools/carrick/issues/2738)) ([65b841f](https://github.com/carrick-tools/carrick/commit/65b841f0493450fd40e5bc6ebcc93b65d5b647bb))
* **sidecar:** read a serialised body through its property, and a request body's literals unwidened ([#2010](https://github.com/carrick-tools/carrick/issues/2010), [#2011](https://github.com/carrick-tools/carrick/issues/2011)) ([#2710](https://github.com/carrick-tools/carrick/issues/2710)) ([30ab41c](https://github.com/carrick-tools/carrick/commit/30ab41cc68fd1cd0d7cd5abf2426d105c44955ee))
* **sidecar:** the retype abstains on a call returned from a function that declares no body ([#2743](https://github.com/carrick-tools/carrick/issues/2743)) ([#2744](https://github.com/carrick-tools/carrick/issues/2744)) ([e6a882e](https://github.com/carrick-tools/carrick/commit/e6a882e4ce893be314ad04ac068ec807dd14b4f5))
* **trace:** a router exported under another name reads through to its instance ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R3) ([#2732](https://github.com/carrick-tools/carrick/issues/2732)) ([3b6732a](https://github.com/carrick-tools/carrick/commit/3b6732ad1c714e62441966865d0f7bba9e5a7138))
* **withdraw:** a spanless model row is placed at the call its span id names ([#2726](https://github.com/carrick-tools/carrick/issues/2726)) ([#2739](https://github.com/carrick-tools/carrick/issues/2739)) ([2775f06](https://github.com/carrick-tools/carrick/commit/2775f063116e00fb31140abfca761a674e418415))

## [0.3.127](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.126...carrick-v0.3.127) (2026-10-23)


### Features

* **discovery:** walk into a sibling service's code with its own rows ([#2618](https://github.com/carrick-tools/carrick/issues/2618) slice 1) ([#2643](https://github.com/carrick-tools/carrick/issues/2643)) ([55443fd](https://github.com/carrick-tools/carrick/commit/55443fdb42e523179c43024dbc472ba45b9bb156))
* **dispatch:** rows, fold and leads from the handler records, the method code's fact (R4b T3b) ([#2689](https://github.com/carrick-tools/carrick/issues/2689)) ([afac8c9](https://github.com/carrick-tools/carrick/commit/afac8c9a92f6951371f3e5f4325ee1a0a1940de3))


### Bug Fixes

* **discovery:** a type-only package several packages list stands for each of them ([#2661](https://github.com/carrick-tools/carrick/issues/2661)) ([#2688](https://github.com/carrick-tools/carrick/issues/2688)) ([b37a125](https://github.com/carrick-tools/carrick/commit/b37a125f4a2b570791ff5fc516854e817aff6da5))
* **scanner:** a part carries only the modules its candidates name on the lines it shows ([#2486](https://github.com/carrick-tools/carrick/issues/2486)) ([#2690](https://github.com/carrick-tools/carrick/issues/2690)) ([5680cb1](https://github.com/carrick-tools/carrick/commit/5680cb1fab3179141ca91864606b9ba831641a74))
* **sidecar:** a handler's framework-typed parameter is never its response body ([#2685](https://github.com/carrick-tools/carrick/issues/2685)) ([0aedf0f](https://github.com/carrick-tools/carrick/commit/0aedf0fb582a3d6e2dab9d13d9fff83e55382b3c))
* **sidecar:** a local built from the argument and sent unchanged is the body ([#2684](https://github.com/carrick-tools/carrick/issues/2684)) ([c2c4a56](https://github.com/carrick-tools/carrick/commit/c2c4a56b58bc3047274cd6a7ff0ac6662be69067))
* **sidecar:** a yields naming the factory reads the instance it made ([#2663](https://github.com/carrick-tools/carrick/issues/2663)) ([#2665](https://github.com/carrick-tools/carrick/issues/2665)) ([a54b4e1](https://github.com/carrick-tools/carrick/commit/a54b4e15487aceeb2df1afa5774f0076e0b56779))
* **sidecar:** read a route's handler past its middleware and through a wrapper call ([#2472](https://github.com/carrick-tools/carrick/issues/2472) P3-2b) ([#2683](https://github.com/carrick-tools/carrick/issues/2683)) ([19b327f](https://github.com/carrick-tools/carrick/commit/19b327fd400720f4f2322f803f10a9c191123f06))
* **sidecar:** retype reads a body bound by a .then callback or a Promise.all destructuring ([#2472](https://github.com/carrick-tools/carrick/issues/2472) P3-4) ([#2682](https://github.com/carrick-tools/carrick/issues/2682)) ([f3b6778](https://github.com/carrick-tools/carrick/commit/f3b67784da0a3d03589ca344c880570dd7075012))
* **trace:** read the arguments before a spread, so a registration with spread handlers is a site ([#2662](https://github.com/carrick-tools/carrick/issues/2662)) ([#2667](https://github.com/carrick-tools/carrick/issues/2667)) ([e87ee05](https://github.com/carrick-tools/carrick/commit/e87ee05f0f9b1b2bdf0e4dedb98a9aa6e8fb37b9))


### Refactoring

* **fact-files:** delete reader_only, a kept candidate feeds every pass (F0, [#2440](https://github.com/carrick-tools/carrick/issues/2440)) ([#2679](https://github.com/carrick-tools/carrick/issues/2679)) ([ba466f0](https://github.com/carrick-tools/carrick/commit/ba466f073e2e014b9ec6edba7e053d4e653a6d5d))


### CI/CD

* link the linux binaries against glibc 2.28 and check the floor at release ([#2223](https://github.com/carrick-tools/carrick/issues/2223)) ([0a0ea99](https://github.com/carrick-tools/carrick/commit/0a0ea9916301d896e06d68341c711e73ce0b2c69))

## [0.3.126](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.125...carrick-v0.3.126) (2026-10-23)


### Features

* **call-graph:** take a call-bound receiver's member edge from the call row ([#2615](https://github.com/carrick-tools/carrick/issues/2615)) ([#2623](https://github.com/carrick-tools/carrick/issues/2623)) ([bd3996b](https://github.com/carrick-tools/carrick/commit/bd3996b495039d6dd13b27db5198b27485ee3845))
* **decided-sites:** read the stated values of a scope prefix (record-only) ([#2644](https://github.com/carrick-tools/carrick/issues/2644)) ([26ff5f7](https://github.com/carrick-tools/carrick/commit/26ff5f7c8d87f42da8a08662f59be8236aac8064))
* **decided-sites:** scope and mount edges and the composed path (record-only, [#2474](https://github.com/carrick-tools/carrick/issues/2474) R2b) ([#2637](https://github.com/carrick-tools/carrick/issues/2637)) ([beb628a](https://github.com/carrick-tools/carrick/commit/beb628a66d5b21f04af8777f8fa7ed1fb12134d2))
* **decided-sites:** the instance root per deciding caller (record-only) ([#2606](https://github.com/carrick-tools/carrick/issues/2606)) ([9792f5e](https://github.com/carrick-tools/carrick/commit/9792f5e762e718efa72afad061d123b6725324c9))
* **discovery:** follow the values a callee holds through its callers ([#2432](https://github.com/carrick-tools/carrick/issues/2432) slice A) ([#2642](https://github.com/carrick-tools/carrick/issues/2642)) ([23bb7c5](https://github.com/carrick-tools/carrick/commit/23bb7c510b0e3d2e4ad1cbb8dbfb5481cc0baa06))
* **discovery:** route sites by the receiver's declaration, each naming its receiver (record-only) ([#2587](https://github.com/carrick-tools/carrick/issues/2587)) ([5627971](https://github.com/carrick-tools/carrick/commit/56279717a5cc73bfad07f9be5b6d0831c6984b0a))
* **discovery:** say why a call it cannot follow was not followed (T2 of [#2613](https://github.com/carrick-tools/carrick/issues/2613)) ([#2620](https://github.com/carrick-tools/carrick/issues/2620)) ([127036a](https://github.com/carrick-tools/carrick/commit/127036adf60d3bc077621ce364bc46983d403e31))
* **dispatch:** handler records, record-only behind the receiver trace (R4b T3a) ([#2646](https://github.com/carrick-tools/carrick/issues/2646)) ([0f953ac](https://github.com/carrick-tools/carrick/commit/0f953acc3a704953a8203394736a828080e06353))
* **dispatch:** routes chosen by comparing the request's path and method, record-only ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R4a) ([#2605](https://github.com/carrick-tools/carrick/issues/2605)) ([e977468](https://github.com/carrick-tools/carrick/commit/e9774684e53800b1ea5e8cb637105258148c14c1))
* **engine:** record the fact layer's file set before the reader dispatches ([#2613](https://github.com/carrick-tools/carrick/issues/2613) T1) ([#2621](https://github.com/carrick-tools/carrick/issues/2621)) ([964d617](https://github.com/carrick-tools/carrick/commit/964d617061627b42505e721483bbc5905ca204ea))
* **scanner:** ask the store for a global the runtime's types declare ([#2445](https://github.com/carrick-tools/carrick/issues/2445)) ([#2633](https://github.com/carrick-tools/carrick/issues/2633)) ([a5550e8](https://github.com/carrick-tools/carrick/commit/a5550e80349e8a7eff7b825f6545404956975d20))
* **scan:** the fact layer chooses the file reader's files behind CARRICK_FACT_FILES ([#2613](https://github.com/carrick-tools/carrick/issues/2613) T3) ([#2625](https://github.com/carrick-tools/carrick/issues/2625)) ([641ed7c](https://github.com/carrick-tools/carrick/commit/641ed7c21c937d2bc09b810cf74d54037eb5eab5))
* **sidecar:** a verified scope verdict names the declarations its member resolves to ([#2636](https://github.com/carrick-tools/carrick/issues/2636)) ([#2639](https://github.com/carrick-tools/carrick/issues/2639)) ([72713e6](https://github.com/carrick-tools/carrick/commit/72713e65b0ad90ab3b11a3154b37955f3cdbab56))
* **sidecar:** implementations action for calls through bodyless declarations ([#2432](https://github.com/carrick-tools/carrick/issues/2432) slice B) ([#2632](https://github.com/carrick-tools/carrick/issues/2632)) ([1474710](https://github.com/carrick-tools/carrick/commit/1474710d09dca49e6d371cc50a01fca73cb9f5e4))
* **sidecar:** position rows state which calls run the function they are handed ([#2634](https://github.com/carrick-tools/carrick/issues/2634)) ([#2645](https://github.com/carrick-tools/carrick/issues/2645)) ([c318644](https://github.com/carrick-tools/carrick/commit/c318644a68e2696fce77d2e6287a83a80ffa45a8))
* **sidecar:** verify and list a runtime types global under node:&lt;file&gt; ([#2445](https://github.com/carrick-tools/carrick/issues/2445) slice 2) ([#2631](https://github.com/carrick-tools/carrick/issues/2631)) ([a0ec643](https://github.com/carrick-tools/carrick/commit/a0ec64301389a7b26997a92d2e508adb3416cc60))
* **site-questions:** handler record and routes answer on the wire (R4b T1) ([#2612](https://github.com/carrick-tools/carrick/issues/2612)) ([3b68977](https://github.com/carrick-tools/carrick/commit/3b689772787bf0ee03b8dc24ec4826a8c5ab98d0))


### Bug Fixes

* **scanner:** a final loss is named apart on the upload and the blob, never owed ([#2488](https://github.com/carrick-tools/carrick/issues/2488)) ([#2622](https://github.com/carrick-tools/carrick/issues/2622)) ([847ddbe](https://github.com/carrick-tools/carrick/commit/847ddbee78240e0533f9ebe1db4f05d3ee6a798f))
* **sidecar:** a body sent only when given is the argument sent unchanged ([#2670](https://github.com/carrick-tools/carrick/issues/2670)) ([e9b81ab](https://github.com/carrick-tools/carrick/commit/e9b81aba9aeb264c70a3e7f2b698b03642100eaa))
* **sidecar:** a client method's argument is not the body it builds; re-apply [#2593](https://github.com/carrick-tools/carrick/issues/2593) ([#2628](https://github.com/carrick-tools/carrick/issues/2628)) ([#2650](https://github.com/carrick-tools/carrick/issues/2650)) ([05afd6f](https://github.com/carrick-tools/carrick/commit/05afd6f229589ec91c10cdffc38564d3a6b7ddc5))
* **sidecar:** a converter's return type is not the response body it was handed ([#2601](https://github.com/carrick-tools/carrick/issues/2601)) ([6ceee14](https://github.com/carrick-tools/carrick/commit/6ceee1472acd685742ef5ef529192adeea594a1b))
* **sidecar:** a verified verdict names the declaration its call row names ([#2654](https://github.com/carrick-tools/carrick/issues/2654)) ([#2659](https://github.com/carrick-tools/carrick/issues/2659)) ([447b51c](https://github.com/carrick-tools/carrick/commit/447b51cf79c74d3eea64aef1fd097482f15a3bee))
* **sidecar:** list the app an overloaded default-export maker returns ([#2617](https://github.com/carrick-tools/carrick/issues/2617)) ([#2619](https://github.com/carrick-tools/carrick/issues/2619)) ([526efa5](https://github.com/carrick-tools/carrick/commit/526efa5a420cc3f21c41470c7a7b800eb85cefb5))
* **sidecar:** list the instance of an overloaded maker exported by name ([#2640](https://github.com/carrick-tools/carrick/issues/2640)) ([#2641](https://github.com/carrick-tools/carrick/issues/2641)) ([6c4dd0d](https://github.com/carrick-tools/carrick/commit/6c4dd0d649573f2416c6280a449edd8dc013eb0f))
* **sidecar:** name a package the module graph places outside the root ([#2599](https://github.com/carrick-tools/carrick/issues/2599)) ([#2653](https://github.com/carrick-tools/carrick/issues/2653)) ([9b858dd](https://github.com/carrick-tools/carrick/commit/9b858dd056547502e57c3f95d744fb8b73275b45))
* **sidecar:** read a scope's mounts parameter with the member's own type parameters erased ([#2652](https://github.com/carrick-tools/carrick/issues/2652)) ([#2657](https://github.com/carrick-tools/carrick/issues/2657)) ([904368e](https://github.com/carrick-tools/carrick/commit/904368e50faf31f868c2d473ff7638f0f45783f0))
* **site:** fold a reader row at a caller onto the request its callee states ([#2614](https://github.com/carrick-tools/carrick/issues/2614)) ([#2624](https://github.com/carrick-tools/carrick/issues/2624)) ([0707a59](https://github.com/carrick-tools/carrick/commit/0707a5975c6a273b7a7da6c57b78fcd5175d0a87))


### Refactoring

* **call-graph:** delete the function-type annotation reader (C5, [#2440](https://github.com/carrick-tools/carrick/issues/2440) target 5) ([#2626](https://github.com/carrick-tools/carrick/issues/2626)) ([7b172bc](https://github.com/carrick-tools/carrick/commit/7b172bc7f37177b873a9ecbc508b98b68ac93408))

## [0.3.125](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.124...carrick-v0.3.125) (2026-10-22)


### Features

* **site:** payload slots on the site record; capture reads them behind CARRICK_SITE_PAYLOADS ([#2602](https://github.com/carrick-tools/carrick/issues/2602)) ([e2f0c84](https://github.com/carrick-tools/carrick/commit/e2f0c84b77c18c74144b84c5325b8a7b4569fe33))


### Bug Fixes

* convert site-row type request spans to TypeScript positions ([#2607](https://github.com/carrick-tools/carrick/issues/2607)) ([c6613f0](https://github.com/carrick-tools/carrick/commit/c6613f0bad23a4db5739b93c18872ef75f9580ae))
* **sidecar:** a service with no config at its root types each file under its nearest tsconfig/jsconfig ([#2585](https://github.com/carrick-tools/carrick/issues/2585)) ([76be644](https://github.com/carrick-tools/carrick/commit/76be64411398239cab6850f4fc39f847a686b8a2))
* **sidecar:** read the type a value's own function states when the compiler types it any/unknown ([#2600](https://github.com/carrick-tools/carrick/issues/2600)) ([02d7e37](https://github.com/carrick-tools/carrick/commit/02d7e373e697b7293e2474d7db88bc5c3f42ad2d))
* **sidecar:** serve a side with a declared any member as its shape, judge its closed members ([#2591](https://github.com/carrick-tools/carrick/issues/2591)) ([#2597](https://github.com/carrick-tools/carrick/issues/2597)) ([fd9b8c7](https://github.com/carrick-tools/carrick/commit/fd9b8c730feeb62e935a943371d6f560348137f5))

## [0.3.124](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.123...carrick-v0.3.124) (2026-10-22)


### Features

* **change-scope:** a carried service states its call-through facts from the stored blob ([#2577](https://github.com/carrick-tools/carrick/issues/2577)) ([c2992bf](https://github.com/carrick-tools/carrick/commit/c2992bff040ed3d3b126726561e77d60d084fb75)), closes [#2378](https://github.com/carrick-tools/carrick/issues/2378)
* **change-scope:** an untracked runner config and a version-only manifest bump no longer re-analyse every service ([#2571](https://github.com/carrick-tools/carrick/issues/2571)) ([8a47c83](https://github.com/carrick-tools/carrick/commit/8a47c83e8fcff67c5a6a11078af6aded6d050524))
* **scan:** state each service's fallbacks to the old path for the parent reading the scan ([#2579](https://github.com/carrick-tools/carrick/issues/2579)) ([18e075b](https://github.com/carrick-tools/carrick/commit/18e075bf59662e8ab4ad94854bc1367931f8a304))
* **sidecar:** a verified op verdict carries the declarations its member resolves to ([#2582](https://github.com/carrick-tools/carrick/issues/2582)) ([4c0a5f1](https://github.com/carrick-tools/carrick/commit/4c0a5f129863c472f9b2efe79671132b1480eef1))
* **sidecar:** route fields in label v2 ([#2474](https://github.com/carrick-tools/carrick/issues/2474) R0) ([#2583](https://github.com/carrick-tools/carrick/issues/2583)) ([2042710](https://github.com/carrick-tools/carrick/commit/2042710db7863d8063d0ab9aa941a6a019558dcc))


### Bug Fixes

* **retype:** retype a carried consumer's calls under --changed-only ([#2576](https://github.com/carrick-tools/carrick/issues/2576)) ([0227289](https://github.com/carrick-tools/carrick/commit/02272893ec93f5c7ec9d01a5d0797e89122e1738)), closes [#2567](https://github.com/carrick-tools/carrick/issues/2567)
* **sidecar:** a verified op's declarations are named from the scan root, as position rows are ([#2584](https://github.com/carrick-tools/carrick/issues/2584)) ([2070d40](https://github.com/carrick-tools/carrick/commit/2070d40c73d6244b98d00ef4c27e87bc3aff6074))

## [0.3.123](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.122...carrick-v0.3.123) (2026-10-21)


### Features

* **boundary:** state which services were scanned unprepared ([#2559](https://github.com/carrick-tools/carrick/issues/2559)) ([61d2372](https://github.com/carrick-tools/carrick/commit/61d23727dfdef8df00f619b891238a6b13b243e0))
* **derive:** state each service's reached set and offer the rest as units ([#2550](https://github.com/carrick-tools/carrick/issues/2550)) ([9cdcbcd](https://github.com/carrick-tools/carrick/commit/9cdcbcd29d37ca4e3f945cf7fc87626594a2bb82))
* **position-rows:** drop impl rows from the walk; rows format v4 ([#2561](https://github.com/carrick-tools/carrick/issues/2561)) ([#2570](https://github.com/carrick-tools/carrick/issues/2570)) ([5bf4514](https://github.com/carrick-tools/carrick/commit/5bf45148392d31dd57b3dce8b991fe87fd6541f9))


### Bug Fixes

* **deps:** bump rustls-webpki to 0.103.16 and webpki-roots to 1.0.10 ([#2554](https://github.com/carrick-tools/carrick/issues/2554)) ([3d506ac](https://github.com/carrick-tools/carrick/commit/3d506ac097eb965e903c1eae59e8ac8901813679)), closes [#2551](https://github.com/carrick-tools/carrick/issues/2551)
* **position-rows:** bound the rows join and convert spans by a per-file table ([#2574](https://github.com/carrick-tools/carrick/issues/2574)) ([f2b0557](https://github.com/carrick-tools/carrick/commit/f2b05578f3d97f653e8244fd89dd6d010c5f0113))
* **request_summary:** read a call through an unresolved import from the call graph ([#2557](https://github.com/carrick-tools/carrick/issues/2557)) ([#2573](https://github.com/carrick-tools/carrick/issues/2573)) ([ed228a9](https://github.com/carrick-tools/carrick/commit/ed228a94739f7d423a8e10159c16084ebf369804))

## [0.3.122](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.121...carrick-v0.3.122) (2026-10-20)


### Bug Fixes

* **request_summary:** a value that reads as several written paths states no row ([#2547](https://github.com/carrick-tools/carrick/issues/2547)) ([512bd32](https://github.com/carrick-tools/carrick/commit/512bd32ac1497b9c2f16dc7356b620aa6d73da00))
* **request_summary:** keep the path every return of a module builder writes ([#2542](https://github.com/carrick-tools/carrick/issues/2542)) ([3826714](https://github.com/carrick-tools/carrick/commit/38267140858ad4a70a8be48d2ebacdfcf06cf7a6)), closes [#2536](https://github.com/carrick-tools/carrick/issues/2536)
* **request_summary:** read an imported constant or builder as its own module reads it ([#2546](https://github.com/carrick-tools/carrick/issues/2546)) ([1bd6a8c](https://github.com/carrick-tools/carrick/commit/1bd6a8c0410036bbecd5908975c6fa918a0eef35))
* **scanner:** scope an in-process site row to its service whatever its kind ([#2544](https://github.com/carrick-tools/carrick/issues/2544)) ([96d6f72](https://github.com/carrick-tools/carrick/commit/96d6f72440cfc72cc9a15e769a6e54ce800893ee)), closes [#2538](https://github.com/carrick-tools/carrick/issues/2538)
* **site-rows:** drop a lead on a line the blob already holds a row at ([#2545](https://github.com/carrick-tools/carrick/issues/2545)) ([2cc3878](https://github.com/carrick-tools/carrick/commit/2cc3878933b559051d80ea508b3e7c0a83ddfdb1))

## [0.3.121](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.120...carrick-v0.3.121) (2026-10-19)


### Features

* **site:** a call that hands a maker its function states no row; a reserved name states no site (S1, S2) ([#2532](https://github.com/carrick-tools/carrick/issues/2532)) ([10c5443](https://github.com/carrick-tools/carrick/commit/10c54433fc1db5bc0c1d5df4d4c3ba25fa9c61f6))
* **site:** a site's path is the summaries' composition; a label-only row needs a code name or an agreeing reader row ([#2519](https://github.com/carrick-tools/carrick/issues/2519), [#2520](https://github.com/carrick-tools/carrick/issues/2520)) ([#2521](https://github.com/carrick-tools/carrick/issues/2521)) ([f168503](https://github.com/carrick-tools/carrick/commit/f1685039ecdcbdfc96dd714f237f2ce0e1699481))


### Bug Fixes

* **sidecar:** spell keyof event maps through the heritage type argument ([#2530](https://github.com/carrick-tools/carrick/issues/2530)) ([eff5e9c](https://github.com/carrick-tools/carrick/commit/eff5e9c4e3a820a2f844fdebaa65dd1f8e5f324d)), closes [#2527](https://github.com/carrick-tools/carrick/issues/2527)
* **site:** a site row writes no source text, yields to the summaries' placement, and carries its instance's base ([#2524](https://github.com/carrick-tools/carrick/issues/2524)) ([#2528](https://github.com/carrick-tools/carrick/issues/2528)) ([8ab2c45](https://github.com/carrick-tools/carrick/commit/8ab2c453a485e2a050898d6199157379bf196ebd))

## [0.3.120](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.119...carrick-v0.3.120) (2026-10-18)


### Features

* **doctor:** no workflow warning where Carrick builds the index ([#2514](https://github.com/carrick-tools/carrick/issues/2514)) ([b4edb7f](https://github.com/carrick-tools/carrick/commit/b4edb7f145f84211055480518f211e15de88ae0c))
* **init:** set up a cloud-built workspace without questions ([#2291](https://github.com/carrick-tools/carrick/issues/2291)) ([f1455d6](https://github.com/carrick-tools/carrick/commit/f1455d61c91798a62217913efd0f665a9aa40997)), closes [#2219](https://github.com/carrick-tools/carrick/issues/2219)
* **sidecar:** decl rows list each declaration of a member read on a union ([#2448](https://github.com/carrick-tools/carrick/issues/2448) slice B) ([#2512](https://github.com/carrick-tools/carrick/issues/2512)) ([66400e9](https://github.com/carrick-tools/carrick/commit/66400e99de33a650f47f45c694d98ad848062b5c))
* **site:** a call on an export with no op claim is a lead, not a vanishing ([#2515](https://github.com/carrick-tools/carrick/issues/2515)) ([#2516](https://github.com/carrick-tools/carrick/issues/2516)) ([ee7ab2a](https://github.com/carrick-tools/carrick/commit/ee7ab2a1403e1498950a9b2499b12051f8df167b))
* **site:** route sites are not asked; a lead only where no row stands ([#2517](https://github.com/carrick-tools/carrick/issues/2517)) ([#2518](https://github.com/carrick-tools/carrick/issues/2518)) ([31202e3](https://github.com/carrick-tools/carrick/commit/31202e315b2312de99e624c06b25a831ce1ccd94))

## [0.3.119](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.118...carrick-v0.3.119) (2026-10-18)


### Features

* **library-store:** ask every network role when site questions are on ([#2436](https://github.com/carrick-tools/carrick/issues/2436)) ([#2503](https://github.com/carrick-tools/carrick/issues/2503)) ([fca47c3](https://github.com/carrick-tools/carrick/commit/fca47c350c8edf5de0d88bc3722757c6a9bec5b3))
* **library-store:** ask the store for the language's own library (lib: keys) ([#2504](https://github.com/carrick-tools/carrick/issues/2504)) ([#2509](https://github.com/carrick-tools/carrick/issues/2509)) ([6c0e6db](https://github.com/carrick-tools/carrick/commit/6c0e6db0cbf930c25e3e2d527c98f3afa17adfa4))
* **sidecar:** library claims and listings for the default library's globals (lib: keys) ([#2502](https://github.com/carrick-tools/carrick/issues/2502)) ([68c7bcb](https://github.com/carrick-tools/carrick/commit/68c7bcbe9186938da74ba3cbaded073cc701fca2))


### Bug Fixes

* **discovery:** a member call on a factory's instance reaches the store's op ([#2506](https://github.com/carrick-tools/carrick/issues/2506)) ([#2507](https://github.com/carrick-tools/carrick/issues/2507)) ([a025e5c](https://github.com/carrick-tools/carrick/commit/a025e5cac8762bbc9e91f05815b8d393a482c7c6))
* **discovery:** match a row by name only when its package publishes that name; read an export= target as default ([#2508](https://github.com/carrick-tools/carrick/issues/2508)) ([#2511](https://github.com/carrick-tools/carrick/issues/2511)) ([067fd3a](https://github.com/carrick-tools/carrick/commit/067fd3acdb7eaee284fab533b3363b5be8289147))

## [0.3.118](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.117...carrick-v0.3.118) (2026-10-17)


### Features

* **scanner:** a large file is asked in windows under a 250,000-byte line, and the cloud's size verdict cuts a request smaller ([#2308](https://github.com/carrick-tools/carrick/issues/2308), [#2309](https://github.com/carrick-tools/carrick/issues/2309), [#2310](https://github.com/carrick-tools/carrick/issues/2310)) ([#2476](https://github.com/carrick-tools/carrick/issues/2476)) ([a33c2dd](https://github.com/carrick-tools/carrick/commit/a33c2dda4651f26bea495c9c38d4e2403aa275bb))
* **scanner:** a scan waits for the library packages the store is building ([#2496](https://github.com/carrick-tools/carrick/issues/2496)) ([#2498](https://github.com/carrick-tools/carrick/issues/2498)) ([f9d17ee](https://github.com/carrick-tools/carrick/commit/f9d17ee6383bd08d7821d7debe73dec18e7c7905))
* **scanner:** a site answer is in band only when every asked slot is ([#2495](https://github.com/carrick-tools/carrick/issues/2495)) ([b69d157](https://github.com/carrick-tools/carrick/commit/b69d157e6065bc5ca176a22d203ab8997f6d8262))
* **scanner:** call targets from compiler rows and discovery for every protocol ([#2413](https://github.com/carrick-tools/carrick/issues/2413) D/E, [#2431](https://github.com/carrick-tools/carrick/issues/2431)) ([#2479](https://github.com/carrick-tools/carrick/issues/2479)) ([f6767f6](https://github.com/carrick-tools/carrick/commit/f6767f640565962421c65db1ea00e868eeaeff49))
* **scanner:** possible_calls on the index blob (Part of [#2438](https://github.com/carrick-tools/carrick/issues/2438)) ([#2487](https://github.com/carrick-tools/carrick/issues/2487)) ([9d1b632](https://github.com/carrick-tools/carrick/commit/9d1b6324603c389cdb1ff572aea251f630d48dd0))
* **scanner:** report a discovered call where its name is decided, and keep a record per site ([#2433](https://github.com/carrick-tools/carrick/issues/2433), [#2435](https://github.com/carrick-tools/carrick/issues/2435)) ([#2478](https://github.com/carrick-tools/carrick/issues/2478)) ([efb4575](https://github.com/carrick-tools/carrick/commit/efb4575402b687b732285246587a0e860c6831dc))
* **scanner:** send the repo's declared service set on each write (Part of carrick-cloud[#909](https://github.com/carrick-tools/carrick/issues/909)) ([#2481](https://github.com/carrick-tools/carrick/issues/2481)) ([61d509c](https://github.com/carrick-tools/carrick/commit/61d509c86ebb1457fb557a0af66deb910148f66a))
* **scanner:** site answers become rows and fold with the reader's rows, behind CARRICK_SITE_QUESTIONS (Part of [#2439](https://github.com/carrick-tools/carrick/issues/2439)) ([#2493](https://github.com/carrick-tools/carrick/issues/2493)) ([ce4bc2f](https://github.com/carrick-tools/carrick/commit/ce4bc2f2b757ed6898897cca8b1365abe41d6568))
* **scanner:** site record states an env base, carries the concept's syntax kinds, uses lane 2's wire types ([#2441](https://github.com/carrick-tools/carrick/issues/2441)) ([#2484](https://github.com/carrick-tools/carrick/issues/2484)) ([6ae11fb](https://github.com/carrick-tools/carrick/commit/6ae11fb4ecf893ae9b324969f34a33118c164877))
* **scanner:** with rows, read imported names, instances and getters as the declaration the compiler names ([#2413](https://github.com/carrick-tools/carrick/issues/2413) slice B) ([#2467](https://github.com/carrick-tools/carrick/issues/2467)) ([25781e9](https://github.com/carrick-tools/carrick/commit/25781e970360417b81d76d7cf1ddb3faebd4d345))
* **sidecar:** impl rows for a member whose symbol has no declaration, asked at the use site ([#2430](https://github.com/carrick-tools/carrick/issues/2430), [#2441](https://github.com/carrick-tools/carrick/issues/2441)) ([#2475](https://github.com/carrick-tools/carrick/issues/2475)) ([059c6f2](https://github.com/carrick-tools/carrick/commit/059c6f2c2f55bd00cd13d9b7e65ba29e05168319))
* **sidecar:** per-position rows v2: impl rows name what implements a bodyless declaration, jsx rows record each element ([#2430](https://github.com/carrick-tools/carrick/issues/2430)) ([#2473](https://github.com/carrick-tools/carrick/issues/2473)) ([9eb2696](https://github.com/carrick-tools/carrick/commit/9eb2696885294b030ff073f8fe0241730c2ae09d))
* **site-questions:** the site-question wire contract and client ([#2437](https://github.com/carrick-tools/carrick/issues/2437)) ([#2471](https://github.com/carrick-tools/carrick/issues/2471)) ([36cfc04](https://github.com/carrick-tools/carrick/commit/36cfc04d51c93694438403312e56817ab54cf428))


### Bug Fixes

* **scanner:** a service whose only losses are final is complete, not pending ([#2488](https://github.com/carrick-tools/carrick/issues/2488)) ([#2491](https://github.com/carrick-tools/carrick/issues/2491)) ([64fa795](https://github.com/carrick-tools/carrick/commit/64fa795f76b41820667c747e7dea9339ad972574))
* **scanner:** final-only services read as complete; plainer too-large-file warning ([#2494](https://github.com/carrick-tools/carrick/issues/2494)) ([a101859](https://github.com/carrick-tools/carrick/commit/a101859f47b236c1993b8bed949657494daa6946))
* **sidecar:** returnSaysNothing tracks the conditionals it has walked ([#2500](https://github.com/carrick-tools/carrick/issues/2500)) ([3eba3b0](https://github.com/carrick-tools/carrick/commit/3eba3b0ade5c36b1229bed0fb30f7fe3d5fc4f9e))


### CI/CD

* split the slowest test shard (no test dropped) ([#2470](https://github.com/carrick-tools/carrick/issues/2470)) ([eef3c3e](https://github.com/carrick-tools/carrick/commit/eef3c3eba0019a4059e9fa77b53e8c174ef33aa0))

## [0.3.117](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.116...carrick-v0.3.117) (2026-10-17)


### Features

* **boundary:** count dropped model endpoints, widen unemitted literal count ([#2389](https://github.com/carrick-tools/carrick/issues/2389)) ([135ea32](https://github.com/carrick-tools/carrick/commit/135ea32a32b43b7245e9c6df337a5b3ce5028d60))
* **scanner:** a call fills a body's spread of the callee's parameter ([#2411](https://github.com/carrick-tools/carrick/issues/2411)) ([#2412](https://github.com/carrick-tools/carrick/issues/2412)) ([cad25f3](https://github.com/carrick-tools/carrick/commit/cad25f3cd1b8941012350a433b6599f90e5fa79e))
* **scanner:** a call proven to send nothing states no call row, whoever stated it ([#2281](https://github.com/carrick-tools/carrick/issues/2281) slice 1) ([#2393](https://github.com/carrick-tools/carrick/issues/2393)) ([c7e7b79](https://github.com/carrick-tools/carrick/commit/c7e7b795a2160102f7dcaf737c6aa7201c13b4a9))
* **scanner:** a class only its own file constructs reads each constructor parameter as the value passed ([#2452](https://github.com/carrick-tools/carrick/issues/2452) slice 1) ([#2455](https://github.com/carrick-tools/carrick/issues/2455)) ([c484c67](https://github.com/carrick-tools/carrick/commit/c484c67f8088ff640efd9105214ad855799542ff))
* **scanner:** a library site reads the keys of a payload written as JSON.stringify(&lt;object&gt;) ([#2453](https://github.com/carrick-tools/carrick/issues/2453)) ([#2458](https://github.com/carrick-tools/carrick/issues/2458)) ([ab9f7b3](https://github.com/carrick-tools/carrick/commit/ab9f7b3494bf94e78c24b6d170d32264112e1b35))
* **scanner:** a model row at a call through the repo's own code takes the request the call reaches ([#1146](https://github.com/carrick-tools/carrick/issues/1146) slice B) ([#2329](https://github.com/carrick-tools/carrick/issues/2329)) ([bb28117](https://github.com/carrick-tools/carrick/commit/bb281171d96ba4485d577db7e694c56cf3369f56))
* **scanner:** a request-summary row's base is read from its end ([#2406](https://github.com/carrick-tools/carrick/issues/2406) slice B) ([#2410](https://github.com/carrick-tools/carrick/issues/2410)) ([76bfb65](https://github.com/carrick-tools/carrick/commit/76bfb659c8e1c744058e48dd49f65fa75fc224b7))
* **scanner:** compose a request URL from parts whose values the source states ([#2457](https://github.com/carrick-tools/carrick/issues/2457)) ([67d6898](https://github.com/carrick-tools/carrick/commit/67d68986b51de59f8ec7b0f4e8b5b90b2030e419))
* **scanner:** keep a made-up-id route on a path literal the file compares ([#2382](https://github.com/carrick-tools/carrick/issues/2382) slice 2) ([#2392](https://github.com/carrick-tools/carrick/issues/2392)) ([6a50ef0](https://github.com/carrick-tools/carrick/commit/6a50ef0d717de9651bcc5902d49fe0bd4632708c))
* **scanner:** name guards, constant names and hop context on the receive-side chains ([#2386](https://github.com/carrick-tools/carrick/issues/2386) slice B2a) ([#2401](https://github.com/carrick-tools/carrick/issues/2401)) ([f006ea5](https://github.com/carrick-tools/carrick/commit/f006ea5d3081c7a6ac5cdecbdf3af34f9d876981))
* **scanner:** named calls, constructions and library receivers on the receive-side chains ([#2386](https://github.com/carrick-tools/carrick/issues/2386) slice B2b) ([#2403](https://github.com/carrick-tools/carrick/issues/2403)) ([7257290](https://github.com/carrick-tools/carrick/commit/7257290cce80d326ff3f5c3574c78af12763c202))
* **scanner:** offer unawaited calls into a same-module request helper (carrick-cloud[#2373](https://github.com/carrick-tools/carrick/issues/2373)) ([#2425](https://github.com/carrick-tools/carrick/issues/2425)) ([73f10c7](https://github.com/carrick-tools/carrick/commit/73f10c70207764a3ba21863768c48da6c098cfcd))
* **scanner:** read a base URL from factory options held in a constant ([#2451](https://github.com/carrick-tools/carrick/issues/2451) slice 1) ([#2456](https://github.com/carrick-tools/carrick/issues/2456)) ([1847a5a](https://github.com/carrick-tools/carrick/commit/1847a5ab372a57b209a262f3e2a83399ec52432f))
* **scanner:** receive-side guard summaries on the request-summary IR ([#2386](https://github.com/carrick-tools/carrick/issues/2386) slice B) ([#2400](https://github.com/carrick-tools/carrick/issues/2400)) ([a619af7](https://github.com/carrick-tools/carrick/commit/a619af73a015dc838c4b23d89efc83ea06b6132d))
* **scanner:** send-side opaque pieces carry the receive side's ends ([#2406](https://github.com/carrick-tools/carrick/issues/2406) slice A) ([#2408](https://github.com/carrick-tools/carrick/issues/2408)) ([4f9912d](https://github.com/carrick-tools/carrick/commit/4f9912d67b1bf22701ec7900ff6933fdce1892db))
* **scanner:** walk every service before the loop, each setup after its own walk ([#2413](https://github.com/carrick-tools/carrick/issues/2413) slice G1) ([#2443](https://github.com/carrick-tools/carrick/issues/2443)) ([a861123](https://github.com/carrick-tools/carrick/commit/a861123d63dadd610eda2b9705787e2cde4f6454))
* **scanner:** walk the compiler rows first and read them before discovery ([#2413](https://github.com/carrick-tools/carrick/issues/2413) slice A) ([#2417](https://github.com/carrick-tools/carrick/issues/2417)) ([5b8daf0](https://github.com/carrick-tools/carrick/commit/5b8daf0d001f49cca455ced60ae07c75e31d42e9))
* **sidecar:** a member with no declaration names the type that owns it ([#2448](https://github.com/carrick-tools/carrick/issues/2448)) ([#2468](https://github.com/carrick-tools/carrick/issues/2468)) ([e76e6b3](https://github.com/carrick-tools/carrick/commit/e76e6b36b639baf84b740833fffab875df82c8bb))
* **sidecar:** label structure v2 in the verifier and the scanner's reader ([#2434](https://github.com/carrick-tools/carrick/issues/2434)) ([#2444](https://github.com/carrick-tools/carrick/issues/2444)) ([9039887](https://github.com/carrick-tools/carrick/commit/90398870f0c053b05559ef306a9b865ad58fa3a3))
* **sidecar:** position rows name the export a require() binding in a TypeScript file refers to ([#2464](https://github.com/carrick-tools/carrick/issues/2464)) ([1384bfb](https://github.com/carrick-tools/carrick/commit/1384bfb0758e0612d47b7afa3bd241ed93eb7a45))
* **sidecar:** record-only per-position compiler rows for each service ([#2405](https://github.com/carrick-tools/carrick/issues/2405)) ([#2409](https://github.com/carrick-tools/carrick/issues/2409)) ([15eb90e](https://github.com/carrick-tools/carrick/commit/15eb90e41fc04c555565fc16b0723a8fa5822df1))
* **sidecar:** type referenced workspace packages from source under their own options, as an editor does ([#2418](https://github.com/carrick-tools/carrick/issues/2418)) ([#2423](https://github.com/carrick-tools/carrick/issues/2423)) ([a43251e](https://github.com/carrick-tools/carrick/commit/a43251e62283223ac73c55cc568ca8982e4f7c34))
* **sidecar:** walk the JS files no owner program takes ([#2413](https://github.com/carrick-tools/carrick/issues/2413) slice 0b) ([#2420](https://github.com/carrick-tools/carrick/issues/2420)) ([ee3a833](https://github.com/carrick-tools/carrick/commit/ee3a833af0b2f183778108de5958f293ef0e2294))


### Bug Fixes

* **request-summary:** a call the source states as an endpoint is no request ([#2388](https://github.com/carrick-tools/carrick/issues/2388)) ([b99ac2d](https://github.com/carrick-tools/carrick/commit/b99ac2dd0b1afbd089b9aa6e74f3749da79d9b69)), closes [#2383](https://github.com/carrick-tools/carrick/issues/2383)
* **scanner:** a call row's client is the AST callee, never the model's pattern_matched ([#2394](https://github.com/carrick-tools/carrick/issues/2394)) ([25ebdb7](https://github.com/carrick-tools/carrick/commit/25ebdb7c7972163220ff8d57ed6e5b254c162e29))
* **scanner:** drop a leading BOM before converting an SWC span for the sidecar ([#2415](https://github.com/carrick-tools/carrick/issues/2415)) ([87ef89f](https://github.com/carrick-tools/carrick/commit/87ef89f5ae52f278a86c270fc2611c5aa5a0027b)), closes [#2407](https://github.com/carrick-tools/carrick/issues/2407)
* **scanner:** index exported object members in every export form and reach them through a default import ([#2396](https://github.com/carrick-tools/carrick/issues/2396)) ([#2398](https://github.com/carrick-tools/carrick/issues/2398)) ([a8ff8ef](https://github.com/carrick-tools/carrick/commit/a8ff8ef385f0fb5c3a32d50626aec8fce978e2db))
* **scanner:** the wrapper-method fold reads the function a call reaches, not the module (Refs [#2384](https://github.com/carrick-tools/carrick/issues/2384)) ([#2395](https://github.com/carrick-tools/carrick/issues/2395)) ([76764c3](https://github.com/carrick-tools/carrick/commit/76764c3452482c3de8c09d55ecc9fc25c4aed2f5))
* **sidecar:** a located error send on a row away from its handler is not the route's response ([#2463](https://github.com/carrick-tools/carrick/issues/2463)) ([#2469](https://github.com/carrick-tools/carrick/issues/2469)) ([8971817](https://github.com/carrick-tools/carrick/commit/897181712137f709c0c0e259e1db6782461aa369))
* **sidecar:** a located error-status send is not the route's response ([#2459](https://github.com/carrick-tools/carrick/issues/2459)) ([c66169f](https://github.com/carrick-tools/carrick/commit/c66169fbddde3649682b4a804eadacc5f1a03c18))
* **sidecar:** a pub/sub pair where only one side is the whole message is not compared ([#2462](https://github.com/carrick-tools/carrick/issues/2462)) ([c1f0c5e](https://github.com/carrick-tools/carrick/commit/c1f0c5ef54975835e19bd74e914106d6e2b10823))
* **sidecar:** name a module symbol in a position row by its file, never an absolute path ([#2419](https://github.com/carrick-tools/carrick/issues/2419)) ([#2446](https://github.com/carrick-tools/carrick/issues/2446)) ([afa6368](https://github.com/carrick-tools/carrick/commit/afa6368429b61620cc488d98b56784cdeff28e31))
* **sidecar:** retype check ignores unused declarations its own rewrite creates ([#2426](https://github.com/carrick-tools/carrick/issues/2426)) ([#2450](https://github.com/carrick-tools/carrick/issues/2450)) ([f0423a1](https://github.com/carrick-tools/carrick/commit/f0423a1fb4ad8f905922318ce3bd19f8707290b1))


### Refactoring

* **scanner:** delete the wrapper_dispatch carry ([#1561](https://github.com/carrick-tools/carrick/issues/1561)) ([#2416](https://github.com/carrick-tools/carrick/issues/2416)) ([e1fb184](https://github.com/carrick-tools/carrick/commit/e1fb18486d0fe6f40c6a03e044d3a4a826591067))

## [0.3.116](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.115...carrick-v0.3.116) (2026-10-14)


### Features

* **call-graph:** a receiver bound from a factory call takes the class the factory states ([#2328](https://github.com/carrick-tools/carrick/issues/2328)) ([5fb814b](https://github.com/carrick-tools/carrick/commit/5fb814b8754239f5efe398e6393787321117f72a)), closes [#1146](https://github.com/carrick-tools/carrick/issues/1146)


### Bug Fixes

* **deps:** bump rustls to 0.23.46 for RUSTSEC-2026-0346..0349 ([#2376](https://github.com/carrick-tools/carrick/issues/2376)) ([7f36fd7](https://github.com/carrick-tools/carrick/commit/7f36fd798c391793dc5f2391c68e52706ba5eedf))
* **git_state:** compare commit trees without reading file contents ([#2366](https://github.com/carrick-tools/carrick/issues/2366)) ([3f9aac7](https://github.com/carrick-tools/carrick/commit/3f9aac71f05d1e42ed2dfed70fdac3e61fef5a88))
* **join:** a body case on a GET or HEAD route is not a dispatch case ([#2324](https://github.com/carrick-tools/carrick/issues/2324)) ([efa9c00](https://github.com/carrick-tools/carrick/commit/efa9c002cc47d9aad9fe4fece65cc1a3208f9c6e))
* **sidecar:** a call located by its first line binds the call on its own line ([#2330](https://github.com/carrick-tools/carrick/issues/2330)) ([9c7d484](https://github.com/carrick-tools/carrick/commit/9c7d484c06dd3f1e9692bca8c570fe40165726c2)), closes [#2114](https://github.com/carrick-tools/carrick/issues/2114)
* **sidecar:** a call result deferred on a type parameter is read through its branches ([#2336](https://github.com/carrick-tools/carrick/issues/2336)) ([af0c7f4](https://github.com/carrick-tools/carrick/commit/af0c7f44d1315b02b740fd0fbc7462f3d94b0199)), closes [#1841](https://github.com/carrick-tools/carrick/issues/1841)
* **sidecar:** a later expression answers for a call only when it restates the value ([#2332](https://github.com/carrick-tools/carrick/issues/2332)) ([3961c39](https://github.com/carrick-tools/carrick/commit/3961c3942256d31af939cc4e58bdcf86433d23a3))
* **sidecar:** a literal already asserted as const is not marked again by the unwidened reading ([#2344](https://github.com/carrick-tools/carrick/issues/2344)) ([800660f](https://github.com/carrick-tools/carrick/commit/800660f35d5cea98d04360e5edb6cb539a39ad4c)), closes [#2343](https://github.com/carrick-tools/carrick/issues/2343)
* **sidecar:** a narrowed unknown and object state no shape ([#2337](https://github.com/carrick-tools/carrick/issues/2337)) ([62e8457](https://github.com/carrick-tools/carrick/commit/62e8457624a8b3ff9cc3c40854da3891247ad6e8)), closes [#2116](https://github.com/carrick-tools/carrick/issues/2116)
* **sidecar:** a published mismatch is judged again with the producer's unwidened response ([#2333](https://github.com/carrick-tools/carrick/issues/2333)) ([4b7b608](https://github.com/carrick-tools/carrick/commit/4b7b60863dca4d8f1a242c3ca0f90c66c77830e5))
* **sidecar:** a registration whose handler reads nothing takes no request body ([#2340](https://github.com/carrick-tools/carrick/issues/2340)) ([4dcbf9c](https://github.com/carrick-tools/carrick/commit/4dcbf9c5b25f8ae548752c30f169fcc1bfde9bb9))
* **sidecar:** the capture reads its anchors in a program that holds the project's augmentation files ([#2327](https://github.com/carrick-tools/carrick/issues/2327)) ([e783397](https://github.com/carrick-tools/carrick/commit/e783397d6929cbd86e20c2ebf4ad500a04992d4a))
* **sidecar:** the compiler arbitrates a producer's model symbol against the read ([#2335](https://github.com/carrick-tools/carrick/issues/2335)) ([266a8fd](https://github.com/carrick-tools/carrick/commit/266a8fde3886a22142de82968f1d923b1cd1ffab))

## [0.3.115](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.114...carrick-v0.3.115) (2026-10-14)


### Bug Fixes

* **cache:** a root named `.` or by a relative path keeps the manifest hash already stored for it ([#2315](https://github.com/carrick-tools/carrick/issues/2315)) ([b826fdc](https://github.com/carrick-tools/carrick/commit/b826fdcdc40c1d6f56e74916c1400a589f2f2cce)), closes [#2314](https://github.com/carrick-tools/carrick/issues/2314)
* **changed-only:** a stored type extraction problem is owed work ([#2302](https://github.com/carrick-tools/carrick/issues/2302)) ([6711cca](https://github.com/carrick-tools/carrick/commit/6711cca1e9bb38eec3215087468d792131df7c72))
* **derive:** a workspace member with no source is no service, and does not fail the scan ([#2305](https://github.com/carrick-tools/carrick/issues/2305)) ([0bd06b4](https://github.com/carrick-tools/carrick/commit/0bd06b4b762895f0dc62fc12107a7bdf7ef0e7f6)), closes [#2298](https://github.com/carrick-tools/carrick/issues/2298)
* **parser:** a file without a source extension is not handed to the script parser ([#2320](https://github.com/carrick-tools/carrick/issues/2320)) ([3f7d712](https://github.com/carrick-tools/carrick/commit/3f7d71219faa950de3cb56a3be5ce25ba8a2caec)), closes [#2300](https://github.com/carrick-tools/carrick/issues/2300)
* **scan:** index gaps go to the debug log, not the scan output a person reads ([#2345](https://github.com/carrick-tools/carrick/issues/2345)) ([b49f57d](https://github.com/carrick-tools/carrick/commit/b49f57d2c5a186b962eb487e8dd093614e8732df))
* **scope:** read a registration scope and its mounts from the source when the model states no row ([#2311](https://github.com/carrick-tools/carrick/issues/2311)) ([d5c9310](https://github.com/carrick-tools/carrick/commit/d5c931061c73438c101d4c6f41356fda238c3c46))
* **sidecar:** follow a re-export into a package of the checkout linked through node_modules ([#2306](https://github.com/carrick-tools/carrick/issues/2306)) ([22735f4](https://github.com/carrick-tools/carrick/commit/22735f44126bc5b2e1dfe06a9df62fac6cccbf46)), closes [#2304](https://github.com/carrick-tools/carrick/issues/2304)

## [0.3.114](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.113...carrick-v0.3.114) (2026-10-12)


### Features

* **findings:** a PR result names the functions the PR added, edited or removed ([#2289](https://github.com/carrick-tools/carrick/issues/2289)) ([d688ac9](https://github.com/carrick-tools/carrick/commit/d688ac9a1d88dd1f2345eed7c6655f7023123665))
* **findings:** a PR result names the index it compared with and counts what it checked ([#2288](https://github.com/carrick-tools/carrick/issues/2288)) ([6134eaa](https://github.com/carrick-tools/carrick/commit/6134eaa8653f6a150376761c892696dad1a042ac))
* **findings:** a PR run marks each dependency conflict against main ([#2286](https://github.com/carrick-tools/carrick/issues/2286)) ([366b979](https://github.com/carrick-tools/carrick/commit/366b979a487453f5f3fbff652562967fa933f645))


### Bug Fixes

* **deps:** update quinn-proto to 0.11.19 for five security advisories ([#2292](https://github.com/carrick-tools/carrick/issues/2292)) ([#2293](https://github.com/carrick-tools/carrick/issues/2293)) ([f17c046](https://github.com/carrick-tools/carrick/commit/f17c0463dab0546117f3214dfec6924b8867841b))
* **findings:** a PR scan of `.` names the functions of a service at the repo root ([#2295](https://github.com/carrick-tools/carrick/issues/2295)) ([9f0b16a](https://github.com/carrick-tools/carrick/commit/9f0b16a8d000d1e6fc2631e88ce8c62fc640b78e))

## [0.3.113](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.112...carrick-v0.3.113) (2026-10-11)


### Features

* **change-scope:** publish the input rule as carrickInputs in the npm manifest ([#2269](https://github.com/carrick-tools/carrick/issues/2269)) ([abdb44c](https://github.com/carrick-tools/carrick/commit/abdb44cf13f95949cef0be33f6ddc4ec5132c50a))
* **engine:** analyse a scan's services side by side, each on a thread with a sidecar of its own ([#2252](https://github.com/carrick-tools/carrick/issues/2252)) ([7362d8c](https://github.com/carrick-tools/carrick/commit/7362d8cf40375816c18925d8c10b09bdb0f49174))
* **install:** CARRICK_INSTALL_UNTRUSTED mode and ship the install script in the npm package ([#2225](https://github.com/carrick-tools/carrick/issues/2225)) ([56e2a4a](https://github.com/carrick-tools/carrick/commit/56e2a4aea4a131235cba67bb5fb9af6da8d23bc7)), closes [#2211](https://github.com/carrick-tools/carrick/issues/2211)
* **release:** state the cache pair in the npm manifest and announce a published CLI ([#2244](https://github.com/carrick-tools/carrick/issues/2244)) ([6fe42af](https://github.com/carrick-tools/carrick/commit/6fe42af7bb562205d5eec3a3813b12075cbed5a3))
* **runner:** a type-checker memory death stops a runner scan with exit 3 ([#2256](https://github.com/carrick-tools/carrick/issues/2256)) ([90c5809](https://github.com/carrick-tools/carrick/commit/90c58091f08c07d139fcb9d2a47f91631eeeb351))
* **scan:** a pull request scan outside Actions takes its context from flags and never uploads ([#2229](https://github.com/carrick-tools/carrick/issues/2229)) ([#2268](https://github.com/carrick-tools/carrick/issues/2268)) ([e1ab2b7](https://github.com/carrick-tools/carrick/commit/e1ab2b7165d032354359c841dfcb972b284a3d5a))
* **scanner:** --changed-only analyses the services whose inputs changed and carries the rest ([#2227](https://github.com/carrick-tools/carrick/issues/2227)) ([#2265](https://github.com/carrick-tools/carrick/issues/2265)) ([055f059](https://github.com/carrick-tools/carrick/commit/055f0597ac73f1af98a02f8774f9abd8b39a73b1))
* **scanner:** --repo and --upload/--no-upload for scans run outside Actions ([#2237](https://github.com/carrick-tools/carrick/issues/2237)) ([48d71bb](https://github.com/carrick-tools/carrick/commit/48d71bbb865d5447b7c78edf8dccb506fae5a47a))
* **scanner:** carrick derive --candidates lists each service's env vars and URL origins ([#2248](https://github.com/carrick-tools/carrick/issues/2248)) ([d228b69](https://github.com/carrick-tools/carrick/commit/d228b6993a199d6e1816d6f81a51a8932731ad08)), closes [#2232](https://github.com/carrick-tools/carrick/issues/2232)
* **sidecar:** bound the compiler's file reads to the checkout under CARRICK_UNTRUSTED_TREE (part 2 of [#2230](https://github.com/carrick-tools/carrick/issues/2230)) ([#2262](https://github.com/carrick-tools/carrick/issues/2262)) ([7b89632](https://github.com/carrick-tools/carrick/commit/7b896320edf408cacebcd9259577f16c0881fca2))
* the four prompt routes take a loopback endpoint and a timeout from the environment ([#2253](https://github.com/carrick-tools/carrick/issues/2253)) ([57fe3ad](https://github.com/carrick-tools/carrick/commit/57fe3add5f15c03a6bea08fa725894d23b097f1c))
* **walk:** an untrusted scan reads no file through a link out of the checkout ([#2259](https://github.com/carrick-tools/carrick/issues/2259)) ([1637586](https://github.com/carrick-tools/carrick/commit/1637586afd38439281798e14d631d8a4bee1b815))


### Bug Fixes

* **action:** close npm tool paths and every .yarnrc.yml in untrusted install mode ([#2250](https://github.com/carrick-tools/carrick/issues/2250)) ([fccf706](https://github.com/carrick-tools/carrick/commit/fccf7067ff3981d44b5249d9f4f5143f669defc4)), closes [#2246](https://github.com/carrick-tools/carrick/issues/2246)
* **action:** install classic Yarn with --ignore-scripts in default mode ([#2264](https://github.com/carrick-tools/carrick/issues/2264)) ([34e8a6d](https://github.com/carrick-tools/carrick/commit/34e8a6d284957653059ae8935dcf75d507fa9a3d))
* **action:** refuse Yarn roots whose lockfile runs code at fetch time in untrusted install mode ([#2261](https://github.com/carrick-tools/carrick/issues/2261)) ([dd909b3](https://github.com/carrick-tools/carrick/commit/dd909b3b8ddc8a2706799209120c17e5960c486c))
* **config:** refuse carrick.json service paths outside the repository ([#2247](https://github.com/carrick-tools/carrick/issues/2247)) ([fb0c0f8](https://github.com/carrick-tools/carrick/commit/fb0c0f8045c7280373e0f24bde3485336f9f8c7f)), closes [#2245](https://github.com/carrick-tools/carrick/issues/2245)
* **dispatch:** a model's dispatch value stands only where its file writes it ([#2224](https://github.com/carrick-tools/carrick/issues/2224)) ([c7bb2c0](https://github.com/carrick-tools/carrick/commit/c7bb2c0c5a38401531964c3f2a1898034efa3bd6)), closes [#2201](https://github.com/carrick-tools/carrick/issues/2201)
* **event-bus:** keep a listener only when the repo owns its receiver ([#2206](https://github.com/carrick-tools/carrick/issues/2206)) ([da98b36](https://github.com/carrick-tools/carrick/commit/da98b36df52f4c0c39cc69afe30275893da1d61e))
* **local:** a no-model re-read of a repo without carrick.json takes the hosted index's config ([#2271](https://github.com/carrick-tools/carrick/issues/2271)) ([9305534](https://github.com/carrick-tools/carrick/commit/93055349eabb9cbb5d796b139c7f72b7ea38dd53))
* **pr-baseline:** main's copy of a service is judged by that service's inputs ([#2228](https://github.com/carrick-tools/carrick/issues/2228)) ([#2266](https://github.com/carrick-tools/carrick/issues/2266)) ([beecb94](https://github.com/carrick-tools/carrick/commit/beecb9414a99a29fa0f0675f4a3e9de71dd47fa6))
* **scanner:** a Bearer scan names its start-scan project on get-cross-repo-data ([#2280](https://github.com/carrick-tools/carrick/issues/2280)) ([9e33050](https://github.com/carrick-tools/carrick/commit/9e330506d03366199ebd093ad045eecd68374e1a)), closes [#2279](https://github.com/carrick-tools/carrick/issues/2279) [#2195](https://github.com/carrick-tools/carrick/issues/2195)
* **scanner:** partial-clone cache diff compares object ids, so an edited file cannot lose the cache ([#2243](https://github.com/carrick-tools/carrick/issues/2243)) ([ac64aa0](https://github.com/carrick-tools/carrick/commit/ac64aa056bf3845eb3fbb0bba48f4750afad8f75)), closes [#2212](https://github.com/carrick-tools/carrick/issues/2212)
* **sidecar:** a memory death in the capture or the check's compiler reaches the scanner, and runner mode skips the same-size capture retry ([#2209](https://github.com/carrick-tools/carrick/issues/2209)) ([#2255](https://github.com/carrick-tools/carrick/issues/2255)) ([8714773](https://github.com/carrick-tools/carrick/commit/8714773d19e3c5caa9081c0614b804133b2c8bf9))
* **sidecar:** read the value a handler serialises into a status-and-body envelope ([#2204](https://github.com/carrick-tools/carrick/issues/2204)) ([973ba15](https://github.com/carrick-tools/carrick/commit/973ba156f8251822eaa1e2c3a7dfdb86d6ea4db8))
* **walk:** untrusted scan's manifest and GraphQL walks stay inside the checkout ([#2270](https://github.com/carrick-tools/carrick/issues/2270)) ([53ded78](https://github.com/carrick-tools/carrick/commit/53ded78c893d15c0b0c93d919ed80ac2ae126858))


### Refactoring

* **engine:** scan state that assumed one service at a time becomes per service ([#2242](https://github.com/carrick-tools/carrick/issues/2242)) ([687b1f4](https://github.com/carrick-tools/carrick/commit/687b1f4b53222f641ec0ec7df10e6237651b28dd))


### CI/CD

* cancel superseded pull_request runs ([#2194](https://github.com/carrick-tools/carrick/issues/2194)) ([e720aec](https://github.com/carrick-tools/carrick/commit/e720aec5da61461a4aa00e9e644514b7a3d44362))
* gate every job in CI result; smoke the release binary in Build ([#2198](https://github.com/carrick-tools/carrick/issues/2198)) ([449a4be](https://github.com/carrick-tools/carrick/commit/449a4be9e5356cc4845e196e6f4f60f191f99ba8))

## [0.3.112](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.111...carrick-v0.3.112) (2026-10-10)


### Features

* **local:** a checked file names who calls its functions and which operations read its types ([#2067](https://github.com/carrick-tools/carrick/issues/2067)) ([#2163](https://github.com/carrick-tools/carrick/issues/2163)) ([d15bcca](https://github.com/carrick-tools/carrick/commit/d15bcca335c97919598f12680a9093465b14b4ad))
* **npm:** a Read hook gives the agent a file's callers and counterparts before it edits ([#2185](https://github.com/carrick-tools/carrick/issues/2185)) ([c1ad718](https://github.com/carrick-tools/carrick/commit/c1ad718c499cfce049083bdf94ca01d1d6170beb)), closes [#2069](https://github.com/carrick-tools/carrick/issues/2069)


### Bug Fixes

* **lint:** clear clippy errors on current stable and make Linting blocking ([#2162](https://github.com/carrick-tools/carrick/issues/2162)) ([b7840f6](https://github.com/carrick-tools/carrick/commit/b7840f60e4ce42e257798d0dd71c0e1ffb0c2f38))
* **scanner:** a method and a URL one condition chooses are paired across branches ([#2051](https://github.com/carrick-tools/carrick/issues/2051)) ([#2170](https://github.com/carrick-tools/carrick/issues/2170)) ([f1ca46c](https://github.com/carrick-tools/carrick/commit/f1ca46c4fedc3fc67d62cedcec7c68c04b72be07))
* **scanner:** a method declared as a union of verbs states one row per verb ([#2049](https://github.com/carrick-tools/carrick/issues/2049)) ([#2168](https://github.com/carrick-tools/carrick/issues/2168)) ([c845686](https://github.com/carrick-tools/carrick/commit/c845686b75e51bc346fd7e41f855ab294dd3e2e5))
* **scanner:** a URL a conditional chooses states one row per branch ([#2050](https://github.com/carrick-tools/carrick/issues/2050)) ([#2169](https://github.com/carrick-tools/carrick/issues/2169)) ([216ba2c](https://github.com/carrick-tools/carrick/commit/216ba2c8c6ace5d8ae58d061141784f68d016e1f))
* **sidecar:** a request located at a member of the parsed body publishes the body ([#2057](https://github.com/carrick-tools/carrick/issues/2057)) ([#2183](https://github.com/carrick-tools/carrick/issues/2183)) ([49db217](https://github.com/carrick-tools/carrick/commit/49db21742cce047be266e2cb21d6156614828f54))
* **sidecar:** a text locator never binds a fragment of what it names ([#2056](https://github.com/carrick-tools/carrick/issues/2056)) ([#2184](https://github.com/carrick-tools/carrick/issues/2184)) ([b691493](https://github.com/carrick-tools/carrick/commit/b691493d8950de42991889895bc9d6f267e82495))
* **sidecar:** a type alias anchors at its own name ([#2148](https://github.com/carrick-tools/carrick/issues/2148)) ([#2189](https://github.com/carrick-tools/carrick/issues/2189)) ([a72912f](https://github.com/carrick-tools/carrick/commit/a72912f8b249e1b53c0056852d11641c6f18cbf6))
* **sidecar:** the JSON wire form reaches every depth a body has ([#2058](https://github.com/carrick-tools/carrick/issues/2058)) ([#2182](https://github.com/carrick-tools/carrick/issues/2182)) ([69863e0](https://github.com/carrick-tools/carrick/commit/69863e0644c8da55cde8517246654a1fa3515935))


### Performance

* **build:** stamp the commit into release builds only ([#2157](https://github.com/carrick-tools/carrick/issues/2157)) ([#2178](https://github.com/carrick-tools/carrick/issues/2178)) ([412ed88](https://github.com/carrick-tools/carrick/commit/412ed882f0fa53580b022770bec58e58f4cbc709))
* **sidecar:** self-check skips default lib type-checking ([#2166](https://github.com/carrick-tools/carrick/issues/2166)) ([734b6f2](https://github.com/carrick-tools/carrick/commit/734b6f28ada1c413bb05b8f6170d9d777a766924))


### CI/CD

* build the release binary in the merge queue only ([#2192](https://github.com/carrick-tools/carrick/issues/2192)) ([24351f3](https://github.com/carrick-tools/carrick/commit/24351f31bf8f52fcf0395c1279e4b4c02fb4f693)), closes [#2176](https://github.com/carrick-tools/carrick/issues/2176)
* build the unit job once, key each job's cache apart, cache test dependencies only ([#2159](https://github.com/carrick-tools/carrick/issues/2159)) ([6d2d6c8](https://github.com/carrick-tools/carrick/commit/6d2d6c8684f1f39d64238283741ef8e106c79dbf))
* install a prebuilt wasm-bindgen-cli in the wasm smoke job ([#2181](https://github.com/carrick-tools/carrick/issues/2181)) ([a4b9cee](https://github.com/carrick-tools/carrick/commit/a4b9cee096649d8e828424ebc0daea54925fd160)), closes [#2177](https://github.com/carrick-tools/carrick/issues/2177)
* move three heavy fast-integration binaries from (a) to local mode ([#2167](https://github.com/carrick-tools/carrick/issues/2167)) ([f5fbc3c](https://github.com/carrick-tools/carrick/commit/f5fbc3cd1bd4834cdc9cda266f96365d7f549e6d)), closes [#2152](https://github.com/carrick-tools/carrick/issues/2152)
* restore fixture node_modules and the built sidecar from cache in rust-test-setup ([#2179](https://github.com/carrick-tools/carrick/issues/2179)) ([c9d97f2](https://github.com/carrick-tools/carrick/commit/c9d97f2314718ece6eb52956685f4686f0753d4b)), closes [#2175](https://github.com/carrick-tools/carrick/issues/2175)
* run the endpoint smoke on the debug binary inside the steps shard ([#2191](https://github.com/carrick-tools/carrick/issues/2191)) ([595d1f7](https://github.com/carrick-tools/carrick/commit/595d1f78e1a830cc28bbb9e0e1e31addec70a4a2)), closes [#2174](https://github.com/carrick-tools/carrick/issues/2174)
* run the local mode shard under nextest ([#2160](https://github.com/carrick-tools/carrick/issues/2160)) ([5a4ba65](https://github.com/carrick-tools/carrick/commit/5a4ba656bc3af1ade9d0e66982fc01c6dcab953b))
* run the Rust tests on 16 self-compiling shards behind one CI result gate ([#2180](https://github.com/carrick-tools/carrick/issues/2180)) ([8ec0b47](https://github.com/carrick-tools/carrick/commit/8ec0b4785d1b2c57cb712893d8dc0b13e1a1a869))
* split the sidecar rest tests into three shards ([#2190](https://github.com/carrick-tools/carrick/issues/2190)) ([a488b64](https://github.com/carrick-tools/carrick/commit/a488b64703c95a7afb4e44512c937438a94c3289)), closes [#2173](https://github.com/carrick-tools/carrick/issues/2173)
* stop running CI on push to main; save the dependency cache from a lockfile-gated job ([#2171](https://github.com/carrick-tools/carrick/issues/2171)) ([8bfa495](https://github.com/carrick-tools/carrick/commit/8bfa495318663036fd665a37eeb7f5dae1911da4)), closes [#2149](https://github.com/carrick-tools/carrick/issues/2149)

## [0.3.111](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.110...carrick-v0.3.111) (2026-10-09)


### Features

* **compat:** judge a response chosen by a request field against the case the call states ([#2054](https://github.com/carrick-tools/carrick/issues/2054), PR B) ([#2144](https://github.com/carrick-tools/carrick/issues/2144)) ([f28ec13](https://github.com/carrick-tools/carrick/commit/f28ec13198eb3f3480c73f77b57a59a5b3ec3f39))


### Bug Fixes

* **compat:** the type check pairs a call to a dispatching route as the matcher does ([#2059](https://github.com/carrick-tools/carrick/issues/2059)) ([#2143](https://github.com/carrick-tools/carrick/issues/2143)) ([84ffc2d](https://github.com/carrick-tools/carrick/commit/84ffc2d65fe1e6cd63bb3510617a39b0d476cda3))
* **hook:** post-edit prints one file-scoped line, not the service-wide boundary ([#2087](https://github.com/carrick-tools/carrick/issues/2087)) ([abd0bc0](https://github.com/carrick-tools/carrick/commit/abd0bc0f0d48554cbaf3f9d77360ccdf07d8c5b9))
* **join:** every dispatch case of a stated route is a row of its own ([#2048](https://github.com/carrick-tools/carrick/issues/2048)) ([#2078](https://github.com/carrick-tools/carrick/issues/2078)) ([55c05e4](https://github.com/carrick-tools/carrick/commit/55c05e43166e6bf698afa24babbe6ffdee8e2c84))
* **scanner:** read .mjs, .cjs, .mts and .cts files as source ([#2128](https://github.com/carrick-tools/carrick/issues/2128)) ([a8ad6c6](https://github.com/carrick-tools/carrick/commit/a8ad6c6085e8304816c574f62350c1d60408c239))
* **sidecar:** a list whose element has no symbol keeps its depth on the model's symbol ([#1967](https://github.com/carrick-tools/carrick/issues/1967)) ([#2120](https://github.com/carrick-tools/carrick/issues/2120)) ([931f0eb](https://github.com/carrick-tools/carrick/commit/931f0ebf6506285c610b003b5e6fede735d8b699))
* **sidecar:** a located call that produces data is the route's payload, not a send ([#2055](https://github.com/carrick-tools/carrick/issues/2055)) ([#2118](https://github.com/carrick-tools/carrick/issues/2118)) ([13c0721](https://github.com/carrick-tools/carrick/commit/13c0721c32a28a1cdbe0a7b3209e0abbaef932d3))
* **sidecar:** a route's response row located at a send inside its handler is typed from the handler's success sends, and a chained status is read there ([#2005](https://github.com/carrick-tools/carrick/issues/2005)) ([#2079](https://github.com/carrick-tools/carrick/issues/2079)) ([481c7bc](https://github.com/carrick-tools/carrick/commit/481c7bc42fd50862081c60b532dc51a29e3a356f))
* **sidecar:** the no-request-body detail names the call's request config, not a located argument ([#1841](https://github.com/carrick-tools/carrick/issues/1841)) ([#2141](https://github.com/carrick-tools/carrick/issues/2141)) ([d7ad144](https://github.com/carrick-tools/carrick/commit/d7ad1445cac274ea2fa26bab3e18f6e582ddbaa7))
* **types:** a request call that states its URL on its one object argument sends that object's body ([#1841](https://github.com/carrick-tools/carrick/issues/1841)) ([#2130](https://github.com/carrick-tools/carrick/issues/2130)) ([99829ae](https://github.com/carrick-tools/carrick/commit/99829ae66327ea85f19207e4bd6f0e795310a421))


### Refactoring

* build the binary on the library crate ([#2129](https://github.com/carrick-tools/carrick/issues/2129)) ([9b0e420](https://github.com/carrick-tools/carrick/commit/9b0e4200cca6903c7bdd831f89cf271fc875b13b))


### Documentation

* agent capability sheet, pinned to OperationKey, allowJs and the file walk ([#2121](https://github.com/carrick-tools/carrick/issues/2121)) ([556da9d](https://github.com/carrick-tools/carrick/commit/556da9d1753e3526fa53d2a9b446b4e7f8a09329))


### CI/CD

* run lib and fast integration tests with cargo-nextest ([#2119](https://github.com/carrick-tools/carrick/issues/2119)) ([6347abf](https://github.com/carrick-tools/carrick/commit/6347abfd24de44c81af152a1cf9733548e09ea2e))

## [0.3.110](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.109...carrick-v0.3.110) (2026-10-08)


### Features

* **sidecar:** read which incoming-message field picks each member of a response union ([#2054](https://github.com/carrick-tools/carrick/issues/2054), PR A) ([#2083](https://github.com/carrick-tools/carrick/issues/2083)) ([acc0133](https://github.com/carrick-tools/carrick/commit/acc01339665283f8601841e3708326225ab49aba))


### Bug Fixes

* **scanner:** a file git ignores stays out of every walk unless the service's own code imports it ([#1902](https://github.com/carrick-tools/carrick/issues/1902)) ([#2086](https://github.com/carrick-tools/carrick/issues/2086)) ([d95536c](https://github.com/carrick-tools/carrick/commit/d95536ca6cfa179a769952f443ccb7cc7dccf77e))
* **scanner:** a route the service documents and registers is one operation ([#2094](https://github.com/carrick-tools/carrick/issues/2094)) ([#2109](https://github.com/carrick-tools/carrick/issues/2109)) ([bbbab10](https://github.com/carrick-tools/carrick/commit/bbbab107e0896f82dc23ca01e72b0927a1a9edd1))
* **scanner:** a scope prefix the service's own route descriptors corroborate is read ([#2092](https://github.com/carrick-tools/carrick/issues/2092)) ([#2106](https://github.com/carrick-tools/carrick/issues/2106)) ([fbe6cc3](https://github.com/carrick-tools/carrick/commit/fbe6cc3eac4bb17bdc79c6dded0d3d65204527b1))
* **scan:** reword the skipped-repository line (Refs [#1902](https://github.com/carrick-tools/carrick/issues/1902)) ([#2107](https://github.com/carrick-tools/carrick/issues/2107)) ([b8baad0](https://github.com/carrick-tools/carrick/commit/b8baad02b3f6a8badf95706f8bbea6c939bae6df))
* **sidecar:** a response table keyed by status code publishes its 2xx body, not the table ([#1841](https://github.com/carrick-tools/carrick/issues/1841)) ([#2105](https://github.com/carrick-tools/carrick/issues/2105)) ([b2866a4](https://github.com/carrick-tools/carrick/commit/b2866a45fda4384b20eb2e291042f66e10c55419))
* **sidecar:** the run log says what the check found for a same-service mismatch held back as unverifiable ([#2053](https://github.com/carrick-tools/carrick/issues/2053)) ([#2075](https://github.com/carrick-tools/carrick/issues/2075)) ([9d16723](https://github.com/carrick-tools/carrick/commit/9d1672339385b4633ad2999fb45198b4329b4605))
* **sidecar:** the type check installs each transitive dependency at the version the scanned repo installed ([#2091](https://github.com/carrick-tools/carrick/issues/2091), slice A) ([#2102](https://github.com/carrick-tools/carrick/issues/2102)) ([e58b5a0](https://github.com/carrick-tools/carrick/commit/e58b5a0cede9d4b80e2807ed096eb4fb71604a22))
* **types:** a route descriptor never types its route as the descriptor ([#2094](https://github.com/carrick-tools/carrick/issues/2094)) ([#2108](https://github.com/carrick-tools/carrick/issues/2108)) ([4b7e7bd](https://github.com/carrick-tools/carrick/commit/4b7e7bd6cd86c40addc50a91d6aa1155ad6322cd))


### Performance

* **sidecar:** the text locator reads node lines from a per-file index ([#1935](https://github.com/carrick-tools/carrick/issues/1935)) ([#2101](https://github.com/carrick-tools/carrick/issues/2101)) ([9f0cb1e](https://github.com/carrick-tools/carrick/commit/9f0cb1ecb94eeb3081baf1682eae0fbbf831359b))

## [0.3.109](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.108...carrick-v0.3.109) (2026-10-07)


### Features

* **scanner:** count every time limit that runs out, by kind and cost ([#2021](https://github.com/carrick-tools/carrick/issues/2021) part 1) ([#2034](https://github.com/carrick-tools/carrick/issues/2034)) ([956dbac](https://github.com/carrick-tools/carrick/commit/956dbacc6130dde47b86dace7df72944a2012850))
* **scanner:** the retype check has one ceiling for the whole scan and none per service ([#2021](https://github.com/carrick-tools/carrick/issues/2021)) ([#2038](https://github.com/carrick-tools/carrick/issues/2038)) ([2e4b4f8](https://github.com/carrick-tools/carrick/commit/2e4b4f84b4668db20c64c6c5d74ff8e9b6348935))
* **scanner:** the retype check sends one request per consumer file and answers the rest on a pool of sidecar processes ([#1996](https://github.com/carrick-tools/carrick/issues/1996)) ([#2030](https://github.com/carrick-tools/carrick/issues/2030)) ([849c603](https://github.com/carrick-tools/carrick/commit/849c60313c5adccea7478343daa7a2ae8d76a3a1))
* **sidecar:** a pool of sidecar processes scoped to one service answers a pass's requests at once ([#1996](https://github.com/carrick-tools/carrick/issues/1996)) ([#2014](https://github.com/carrick-tools/carrick/issues/2014)) ([cf8ef3c](https://github.com/carrick-tools/carrick/commit/cf8ef3ce8382ad596fd04b89a6c5de3b687a6a0a))
* **sidecar:** a process lists the files its program was built from, and another builds the same program from them ([#2027](https://github.com/carrick-tools/carrick/issues/2027)) ([#2033](https://github.com/carrick-tools/carrick/issues/2033)) ([8a968dd](https://github.com/carrick-tools/carrick/commit/8a968ddd0b5d277d42d759c3f09e10eeedcc7eb2))
* **sidecar:** TypeScript 6 with stableTypeOrdering on every program it builds ([#2019](https://github.com/carrick-tools/carrick/issues/2019)) ([#2023](https://github.com/carrick-tools/carrick/issues/2023)) ([c6292a4](https://github.com/carrick-tools/carrick/commit/c6292a4b4e360b25107e5acd20c3cbd49c3a3382))


### Bug Fixes

* **scanner:** a function row read back from a payload keeps its kind ([#2028](https://github.com/carrick-tools/carrick/issues/2028)) ([#2036](https://github.com/carrick-tools/carrick/issues/2036)) ([473c2a8](https://github.com/carrick-tools/carrick/commit/473c2a8fa648ec75a5f736330a87e421b1020600))
* **scanner:** a pool reads its process's size from the kernel, not from `ps` ([#1996](https://github.com/carrick-tools/carrick/issues/1996)) ([#2039](https://github.com/carrick-tools/carrick/issues/2039)) ([a14229b](https://github.com/carrick-tools/carrick/commit/a14229b21dc9781c2648f751779bece1f04a4352))
* **scanner:** the sidecar deadline is counted, never stated ([#2021](https://github.com/carrick-tools/carrick/issues/2021)) ([#2052](https://github.com/carrick-tools/carrick/issues/2052)) ([9d91e92](https://github.com/carrick-tools/carrick/commit/9d91e92bbb8f34c15bfcd05327492002847f4132))
* **sidecar:** a sidecar exits when the process that started it is gone, and test stand-ins exit when stdin ends ([#2029](https://github.com/carrick-tools/carrick/issues/2029)) ([#2063](https://github.com/carrick-tools/carrick/issues/2063)) ([126e450](https://github.com/carrick-tools/carrick/commit/126e450856922401b7efd51260869249c318e644))

## [0.3.108](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.107...carrick-v0.3.108) (2026-10-06)


### Features

* **scanner:** a call to a route of its own service is type-checked against that route ([#1945](https://github.com/carrick-tools/carrick/issues/1945)) ([#1999](https://github.com/carrick-tools/carrick/issues/1999)) ([ffc8c28](https://github.com/carrick-tools/carrick/commit/ffc8c28a0bddc7db1cc4cfe4c78c1850d21f3392))
* **scanner:** carrick.json takes `exclude`, path patterns a service's scan leaves out ([#1990](https://github.com/carrick-tools/carrick/issues/1990)) ([#2017](https://github.com/carrick-tools/carrick/issues/2017)) ([dbe6b3f](https://github.com/carrick-tools/carrick/commit/dbe6b3f86b689eada568d0dbd629209a4e155e6c))
* **sidecar:** signature inference logs the slowest slots of each batch ([#1985](https://github.com/carrick-tools/carrick/issues/1985)) ([#1991](https://github.com/carrick-tools/carrick/issues/1991)) ([5aa008d](https://github.com/carrick-tools/carrick/commit/5aa008d6a9df8102d9c63a784d0eaea1953ede2c))


### Bug Fixes

* **scanner:** a call to the service's own route is kept as a call row marked own_route, with its edge ([#1944](https://github.com/carrick-tools/carrick/issues/1944)) ([#1984](https://github.com/carrick-tools/carrick/issues/1984)) ([7496780](https://github.com/carrick-tools/carrick/commit/7496780ad5490ac7ec05130d3d0146a22cfe73c0))
* **scanner:** a dot folder git tracks nothing in is left out of every walk, and the scan names it ([#1607](https://github.com/carrick-tools/carrick/issues/1607)) ([#2016](https://github.com/carrick-tools/carrick/issues/2016)) ([c3937c4](https://github.com/carrick-tools/carrick/commit/c3937c464f34547de80c4d8a6c0f8f95b20f233a))
* **scanner:** a model symbol is published only at an array depth something witnessed, as the anchor and as the backfill ([#1967](https://github.com/carrick-tools/carrick/issues/1967)) ([#1970](https://github.com/carrick-tools/carrick/issues/1970)) ([08bdff1](https://github.com/carrick-tools/carrick/commit/08bdff1d063f5e2b83390eaf137fd959216b0a68))
* **scanner:** a route that answers nothing holds a scan for its refusal budget and one probe, whatever the number of files ([#1909](https://github.com/carrick-tools/carrick/issues/1909)) ([#1957](https://github.com/carrick-tools/carrick/issues/1957)) ([49a6a6b](https://github.com/carrick-tools/carrick/commit/49a6a6b597623c2b69c63b1d1430e575e6415ec3))
* **scanner:** a URL handed in through a hook's options or a component's props is stated where the caller fills it in ([#1949](https://github.com/carrick-tools/carrick/issues/1949)) ([#2001](https://github.com/carrick-tools/carrick/issues/2001)) ([50e4e5b](https://github.com/carrick-tools/carrick/commit/50e4e5bf70b9266891492127eac307f06cc5c968))
* **scanner:** a wrapper whose URL is a key of an object parameter states its request at its callers, and a built query ends the path ([#1950](https://github.com/carrick-tools/carrick/issues/1950)) ([#1954](https://github.com/carrick-tools/carrick/issues/1954)) ([ba2d954](https://github.com/carrick-tools/carrick/commit/ba2d954dab4aaa1c8b3a445c48f3509147d6c617))
* **scanner:** a write names no more owed files than the cloud takes, and states the total beside them ([#1955](https://github.com/carrick-tools/carrick/issues/1955)) ([#1959](https://github.com/carrick-tools/carrick/issues/1959)) ([387697d](https://github.com/carrick-tools/carrick/commit/387697de14bc087c92b28e854214e0b41b66babd))
* **scanner:** an options bag a response's init could equally be states a request only where the source says one is sent ([#1986](https://github.com/carrick-tools/carrick/issues/1986)) ([#1994](https://github.com/carrick-tools/carrick/issues/1994)) ([f4d5190](https://github.com/carrick-tools/carrick/commit/f4d519037985b8bfd5cd8c9b8315251a52b319df))
* **scanner:** each service's detection and guidance are asked for as the scan starts, not when the scan reaches the service ([#1895](https://github.com/carrick-tools/carrick/issues/1895)) ([#1947](https://github.com/carrick-tools/carrick/issues/1947)) ([724d59f](https://github.com/carrick-tools/carrick/commit/724d59fcb23c019d5faeb7720fe0bb7fea341f4b))
* **sidecar:** a capture anchor keeps the parameter name its request carries ([#1980](https://github.com/carrick-tools/carrick/issues/1980)) ([#1983](https://github.com/carrick-tools/carrick/issues/1983)) ([39c9e3c](https://github.com/carrick-tools/carrick/commit/39c9e3cb161e4c9a7defdb59eaf09aefcd1da5e1))
* **sidecar:** a capture reports each stage it reaches, and one that dies twice says at which stage and how ([#1916](https://github.com/carrick-tools/carrick/issues/1916)) ([#1951](https://github.com/carrick-tools/carrick/issues/1951)) ([168384c](https://github.com/carrick-tools/carrick/commit/168384c8234399ea3f1b1e4df87fdadf962c1ddc))
* **sidecar:** a capture's emit program is released before the self-check loads its own ([#1916](https://github.com/carrick-tools/carrick/issues/1916)) ([#1976](https://github.com/carrick-tools/carrick/issues/1976)) ([da97eed](https://github.com/carrick-tools/carrick/commit/da97eedab96034a918c9639bdf11dc61eb96c6de))
* **sidecar:** a file route publishes no redirect location or request stream as its contract, and its request is asked at the handler's line ([#807](https://github.com/carrick-tools/carrick/issues/807)) ([#1952](https://github.com/carrick-tools/carrick/issues/1952)) ([efc9487](https://github.com/carrick-tools/carrick/commit/efc9487d9d852a7fe9a4d7a8cee0072d5ee671fa))
* **sidecar:** a union a weak type takes in part is not compared ([#1995](https://github.com/carrick-tools/carrick/issues/1995)) ([#2000](https://github.com/carrick-tools/carrick/issues/2000)) ([8f8ecdc](https://github.com/carrick-tools/carrick/commit/8f8ecdc10d834d9c6f0424591763d1c19b991ccb))
* **sidecar:** resolve_definitions reads the capture stub without building the service's project ([#1927](https://github.com/carrick-tools/carrick/issues/1927)) ([#1964](https://github.com/carrick-tools/carrick/issues/1964)) ([8627643](https://github.com/carrick-tools/carrick/commit/862764344e203285b0f84e49333bfe146bcfb553))


### Documentation

* **skills:** carrick-reuse reads an audit larger than one pass as windows, not a refusal (cloud[#1770](https://github.com/carrick-tools/carrick/issues/1770)) ([#2002](https://github.com/carrick-tools/carrick/issues/2002)) ([ce5131d](https://github.com/carrick-tools/carrick/commit/ce5131d6f885babc795189487a1f1a1111982f92))

## [0.3.107](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.106...carrick-v0.3.107) (2026-10-04)


### Features

* **scanner:** a scan keeps the machine from idle-sleeping until it ends, says so once, and can be told not to ([#1889](https://github.com/carrick-tools/carrick/issues/1889)) ([#1937](https://github.com/carrick-tools/carrick/issues/1937)) ([517571e](https://github.com/carrick-tools/carrick/commit/517571e29305bbc054a8744f35e2a4085dfeb364))


### Bug Fixes

* **scanner:** a capacity refusal costs a file no attempt while its route's refusal budget lasts ([#1893](https://github.com/carrick-tools/carrick/issues/1893)) ([#1908](https://github.com/carrick-tools/carrick/issues/1908)) ([d686981](https://github.com/carrick-tools/carrick/commit/d68698164aefb325ac46cc78555a6e9ebd0d5e2f))
* **scanner:** a consumer response whose source states a generic body is anchored at the outer named type ([#1863](https://github.com/carrick-tools/carrick/issues/1863)) ([1f3577c](https://github.com/carrick-tools/carrick/commit/1f3577cd8b9198cfdb45f56b4012705fd9daeb06)), closes [#1817](https://github.com/carrick-tools/carrick/issues/1817)
* **scanner:** a file whose answer does not fit one response is asked in parts ([#1898](https://github.com/carrick-tools/carrick/issues/1898)) ([#1939](https://github.com/carrick-tools/carrick/issues/1939)) ([d865523](https://github.com/carrick-tools/carrick/commit/d8655238b8e0787b8eccde812bfa31db47de8d4e))
* **scanner:** a git checkout inside a service is not scanned as part of it, so a worktree copy of the repository is neither analysed nor indexed again ([#1902](https://github.com/carrick-tools/carrick/issues/1902)) ([#1906](https://github.com/carrick-tools/carrick/issues/1906)) ([6bad9a2](https://github.com/carrick-tools/carrick/commit/6bad9a2a3bb2120b7da9f4541e59c581f89dbe6f))
* **scanner:** a last attempt the gateway cut is collected, and a file whose answer is final is not asked for again ([#1897](https://github.com/carrick-tools/carrick/issues/1897)) ([#1920](https://github.com/carrick-tools/carrick/issues/1920)) ([da43014](https://github.com/carrick-tools/carrick/commit/da43014e08fb02a408d8e37bc3a97d59ea76a26a))
* **scanner:** a rescan states an event-bus call and a socket emit once, as the cold scan does ([#1874](https://github.com/carrick-tools/carrick/issues/1874)) ([#1879](https://github.com/carrick-tools/carrick/issues/1879)) ([05bda35](https://github.com/carrick-tools/carrick/commit/05bda35903b1e0c07ce804c9f17c956a0c68af2b))
* **scanner:** a service's walk leaves out the services nested in it ([#553](https://github.com/carrick-tools/carrick/issues/553)) ([#1867](https://github.com/carrick-tools/carrick/issues/1867)) ([34258aa](https://github.com/carrick-tools/carrick/commit/34258aaad953be4530ac6e13ebb80474c46cb2f6))
* **scanner:** an anchor the inference fills states where its type is declared ([#1885](https://github.com/carrick-tools/carrick/issues/1885)) ([f2ce2cb](https://github.com/carrick-tools/carrick/commit/f2ce2cb0bfada86a0f855cd32ccc3ec1e3771637)), closes [#1819](https://github.com/carrick-tools/carrick/issues/1819)
* **scanner:** one git repository is one repository to workspace detection, whatever package directories it holds ([#1858](https://github.com/carrick-tools/carrick/issues/1858)) ([#1871](https://github.com/carrick-tools/carrick/issues/1871)) ([08090cc](https://github.com/carrick-tools/carrick/commit/08090cca6a83aa6ec33cd9ff45ba54c0593f155a))
* **scanner:** the retry of owed work waits only for what the model refused for capacity ([#1896](https://github.com/carrick-tools/carrick/issues/1896)) ([#1905](https://github.com/carrick-tools/carrick/issues/1905)) ([8207bb9](https://github.com/carrick-tools/carrick/commit/8207bb9808fe903feec7969df9bf1fa1ad38c55f))
* **scanner:** the type requests go out in file order, so two scans write the bundle and the capture stub in one order ([#1876](https://github.com/carrick-tools/carrick/issues/1876)) ([#1886](https://github.com/carrick-tools/carrick/issues/1886)) ([90dc621](https://github.com/carrick-tools/carrick/commit/90dc621b06cd89e2b98eb243339631ced0a1760a))
* **scanner:** two scans of one tree upload the same bytes: the blob's maps are written with their keys sorted ([#1847](https://github.com/carrick-tools/carrick/issues/1847)) ([#1878](https://github.com/carrick-tools/carrick/issues/1878)) ([d44d7b0](https://github.com/carrick-tools/carrick/commit/d44d7b00fbae8aa67cf57a91abccd60181430c65))
* **sidecar:** a body read taken in place on the call's value is the call's payload ([#1851](https://github.com/carrick-tools/carrick/issues/1851)) ([#1883](https://github.com/carrick-tools/carrick/issues/1883)) ([c26d8e0](https://github.com/carrick-tools/carrick/commit/c26d8e0058158909ace5f4ebed6206bb2297eabf))
* **sidecar:** a call's result holds what await yields for the call's type ([#1877](https://github.com/carrick-tools/carrick/issues/1877)) ([#1888](https://github.com/carrick-tools/carrick/issues/1888)) ([9708e0e](https://github.com/carrick-tools/carrick/commit/9708e0ed6c2d9da679e163f9cc7cb2f5b16c983b))
* **sidecar:** a capture runs in a fresh sidecar process, is asked again if that process dies, and says why it failed ([#1916](https://github.com/carrick-tools/carrick/issues/1916), [#1921](https://github.com/carrick-tools/carrick/issues/1921)) ([#1931](https://github.com/carrick-tools/carrick/issues/1931)) ([9699c6b](https://github.com/carrick-tools/carrick/commit/9699c6b94d7e911bb37efd2614709351368c1b70))
* **sidecar:** a timed-out operation stops its sidecar, and a deadline measures silence ([#1914](https://github.com/carrick-tools/carrick/issues/1914)) ([#1919](https://github.com/carrick-tools/carrick/issues/1919)) ([2cf148d](https://github.com/carrick-tools/carrick/commit/2cf148d95921092e490763cecf40587b81c7af35))
* **sidecar:** a wrapper rule that names a type alias unwraps it ([#1843](https://github.com/carrick-tools/carrick/issues/1843)) ([#1861](https://github.com/carrick-tools/carrick/issues/1861)) ([d6c032d](https://github.com/carrick-tools/carrick/commit/d6c032d84ac724289dff49e925aa70dda760e6e3))
* **sidecar:** every path that names an anchor symbol reports the file that declares it ([#1819](https://github.com/carrick-tools/carrick/issues/1819)) ([#1887](https://github.com/carrick-tools/carrick/issues/1887)) ([a63f82d](https://github.com/carrick-tools/carrick/commit/a63f82d2ce0161505492676984a5f3ef995c0379))
* **sidecar:** partial-emit recovery keeps an alias whose path names a module the stub resolves ([#1773](https://github.com/carrick-tools/carrick/issues/1773)) ([#1856](https://github.com/carrick-tools/carrick/issues/1856)) ([c8aa29e](https://github.com/carrick-tools/carrick/commit/c8aa29ecc298a136ad4cc948b8bd17f475cc361f))
* **sidecar:** the signature pass finds each function from a per-file index and is sent in batches ([#1915](https://github.com/carrick-tools/carrick/issues/1915)) ([#1932](https://github.com/carrick-tools/carrick/issues/1932)) ([0bc23fa](https://github.com/carrick-tools/carrick/commit/0bc23fa94cd3630d2360280b0f95bbe7d43d29fb))
* **sidecar:** the surface entry names an anchor's module in a form the entry resolves ([#1911](https://github.com/carrick-tools/carrick/issues/1911)) ([#1918](https://github.com/carrick-tools/carrick/issues/1918)) ([ec2edc2](https://github.com/carrick-tools/carrick/commit/ec2edc2a959a996a30156a61e2e812b43495c061))

## [0.3.106](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.105...carrick-v0.3.106) (2026-10-03)


### Bug Fixes

* **scanner:** a consumer response is anchored at the body type its source states ([#1845](https://github.com/carrick-tools/carrick/issues/1845)) ([e05aa6e](https://github.com/carrick-tools/carrick/commit/e05aa6ef1f2ecaea3dd1f6a3b1045294b22422dd)), closes [#1817](https://github.com/carrick-tools/carrick/issues/1817)
* **scanner:** the blob's package_json, packages and config_json serialize in one order on every scan ([#1806](https://github.com/carrick-tools/carrick/issues/1806)) ([#1848](https://github.com/carrick-tools/carrick/issues/1848)) ([e145234](https://github.com/carrick-tools/carrick/commit/e145234a3f685f350dfada4d6667ce0f26546e56))
* **scanner:** the model's type symbol anchors an op's response entry, not its request ([#1840](https://github.com/carrick-tools/carrick/issues/1840)) ([01cc577](https://github.com/carrick-tools/carrick/commit/01cc5778f651d1977f463635764dfdec49511f6b)), closes [#1818](https://github.com/carrick-tools/carrick/issues/1818)
* **sidecar:** a call result carrier's payload passes the service's wrapper rules ([#1841](https://github.com/carrick-tools/carrick/issues/1841)) ([#1846](https://github.com/carrick-tools/carrick/issues/1846)) ([19a331a](https://github.com/carrick-tools/carrick/commit/19a331a4a4d6122fd642bde620cefcebd73d2692))
* **sidecar:** a consumer that reads the body as raw text is not judged against a JSON body ([#1842](https://github.com/carrick-tools/carrick/issues/1842)) ([#1852](https://github.com/carrick-tools/carrick/issues/1852)) ([c7c1cc5](https://github.com/carrick-tools/carrick/commit/c7c1cc5d0cd810c249c35e131f42eda46bd8b27d))
* **sidecar:** a literal anchor's name imported from a package resolves through that package ([#1789](https://github.com/carrick-tools/carrick/issues/1789)) ([#1839](https://github.com/carrick-tools/carrick/issues/1839)) ([936a1ae](https://github.com/carrick-tools/carrick/commit/936a1aeef57ecdcf4a98782e42574e3d102d87f3))
* **sidecar:** a literal's bare name resolves through the declaration it was printed for ([#1836](https://github.com/carrick-tools/carrick/issues/1836)) ([#1853](https://github.com/carrick-tools/carrick/issues/1853)) ([2ac30ea](https://github.com/carrick-tools/carrick/commit/2ac30ea3e0a3ba94dd0d91d7953d98b3a7b128d5))
* **sidecar:** the retype check reads the status tests on a read's path together ([#1834](https://github.com/carrick-tools/carrick/issues/1834)) ([#1844](https://github.com/carrick-tools/carrick/issues/1844)) ([cbfbed7](https://github.com/carrick-tools/carrick/commit/cbfbed76e0fe223c4b29e659d6b61703d6493f42))

## [0.3.105](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.104...carrick-v0.3.105) (2026-10-03)


### Bug Fixes

* **cloud_storage:** a sibling blob this build cannot read names the sibling and, when newer, says upgrade ([#1740](https://github.com/carrick-tools/carrick/issues/1740)) ([#1811](https://github.com/carrick-tools/carrick/issues/1811)) ([4479693](https://github.com/carrick-tools/carrick/commit/44796934b8958e6a32cb9bb0101db5769ffc7cfc))
* **hooks:** the pre-commit hook installs the sidecar's dependencies in a fresh worktree ([#1810](https://github.com/carrick-tools/carrick/issues/1810)) ([e21abe3](https://github.com/carrick-tools/carrick/commit/e21abe3facf320ffb8acbb80a66d2278d498d36c))
* **scanner:** a call through an imported object constant takes the request its property makes ([#1783](https://github.com/carrick-tools/carrick/issues/1783)) ([02acd84](https://github.com/carrick-tools/carrick/commit/02acd84f1b37d97f2f2b564addd90c6e8c3d9a69))
* **scanner:** a lazily built client's getter is a factory only when every call of it is found ([#1822](https://github.com/carrick-tools/carrick/issues/1822)) ([a51e7e3](https://github.com/carrick-tools/carrick/commit/a51e7e37eefd89c5a7cc242767bf8600a05955e0)), closes [#1798](https://github.com/carrick-tools/carrick/issues/1798)
* **scanner:** a located GraphQL operation result type is read at the row's field ([#1827](https://github.com/carrick-tools/carrick/issues/1827)) ([8d1ae52](https://github.com/carrick-tools/carrick/commit/8d1ae527e7628748a7dbf12931c2b491fa9952d4)), closes [#1760](https://github.com/carrick-tools/carrick/issues/1760)
* **scanner:** a model row at a call of a helper that maps the body states no response type ([#1805](https://github.com/carrick-tools/carrick/issues/1805)) ([ca8d66a](https://github.com/carrick-tools/carrick/commit/ca8d66af87c7accfca39d59abaf62c4288935e01)), closes [#1801](https://github.com/carrick-tools/carrick/issues/1801)
* **scanner:** a row at a call to a declared function states the body the function's parameters say it sends ([#1816](https://github.com/carrick-tools/carrick/issues/1816)) ([a7b6711](https://github.com/carrick-tools/carrick/commit/a7b6711b92a02f063e4bfd7da24241a43f1e9154))
* **scanner:** detection's import list carries side-effect imports and re-exports ([#1757](https://github.com/carrick-tools/carrick/issues/1757)) ([#1815](https://github.com/carrick-tools/carrick/issues/1815)) ([7fa9ede](https://github.com/carrick-tools/carrick/commit/7fa9edef6934d573a82bff2fbcca6d98259e8b7a))
* **sidecar:** a body read on a consumer's failure path is not the call's response type ([#1814](https://github.com/carrick-tools/carrick/issues/1814)) ([41560f5](https://github.com/carrick-tools/carrick/commit/41560f54c7a6124b4dda3bbb95b351c6aeeb7eed)), closes [#1796](https://github.com/carrick-tools/carrick/issues/1796)
* **sidecar:** a byte body on either side of an http pair reads unverifiable, even when the sides agree ([#1831](https://github.com/carrick-tools/carrick/issues/1831)) ([5b7cb87](https://github.com/carrick-tools/carrick/commit/5b7cb87e7db8997026564fd071c2728e4dadb18d)), closes [#1812](https://github.com/carrick-tools/carrick/issues/1812)
* **sidecar:** a failed check install keeps the verdicts the capture decided ([#1833](https://github.com/carrick-tools/carrick/issues/1833)) ([#1837](https://github.com/carrick-tools/carrick/issues/1837)) ([b157c7a](https://github.com/carrick-tools/carrick/commit/b157c7ada961edd639a64b61bf40b5d2b7d8bd51))
* **sidecar:** a failed check install tells the scanner why ([#1832](https://github.com/carrick-tools/carrick/issues/1832)) ([5db3415](https://github.com/carrick-tools/carrick/commit/5db3415537ba375ae5cda5cc43a9a7385c2a6799)), closes [#1821](https://github.com/carrick-tools/carrick/issues/1821)
* **sidecar:** a GraphQL consumer that names an outer field reads the whole payload, not its one object property ([#1809](https://github.com/carrick-tools/carrick/issues/1809)) ([df1b052](https://github.com/carrick-tools/carrick/commit/df1b052597f5522f2fb5edde760bb5612972d255)), closes [#1764](https://github.com/carrick-tools/carrick/issues/1764)
* **sidecar:** a retype read after an early return on 204 is not on the error path ([#1835](https://github.com/carrick-tools/carrick/issues/1835)) ([954c47c](https://github.com/carrick-tools/carrick/commit/954c47c81d69fbd9fcecd784c7b1021f81139202)), closes [#1813](https://github.com/carrick-tools/carrick/issues/1813)
* **sidecar:** a row the anchor arbitration re-aims or drops stops naming the model's symbol ([#1820](https://github.com/carrick-tools/carrick/issues/1820)) ([283c972](https://github.com/carrick-tools/carrick/commit/283c97229836add77e2f12bd1acea6d803ef0676))
* **sidecar:** a write root inside the scanned repo must sit beneath a .carrick directory ([#1808](https://github.com/carrick-tools/carrick/issues/1808)) ([9ec5e7e](https://github.com/carrick-tools/carrick/commit/9ec5e7ee9dd2f1790807a9a8c415a81670a4af00)), closes [#1768](https://github.com/carrick-tools/carrick/issues/1768)
* **sidecar:** name a symbol-keyed member by its key, not its symbol id ([#1804](https://github.com/carrick-tools/carrick/issues/1804)) ([655ec7a](https://github.com/carrick-tools/carrick/commit/655ec7a79c42d8d341ad481c005cb97259e97208)), closes [#1766](https://github.com/carrick-tools/carrick/issues/1766)
* **sidecar:** the capture record says where a type does not resolve in the emitted tree ([#1838](https://github.com/carrick-tools/carrick/issues/1838)) ([83ef777](https://github.com/carrick-tools/carrick/commit/83ef777f57e31adf7b00fafe19cc60748a518b71)), closes [#1446](https://github.com/carrick-tools/carrick/issues/1446) [#1165](https://github.com/carrick-tools/carrick/issues/1165)
* **sidecar:** the capture's line fallback abstains on a declaration's name ([#1825](https://github.com/carrick-tools/carrick/issues/1825)) ([f006107](https://github.com/carrick-tools/carrick/commit/f006107ad5c57fe478ff596385e9e2ba844097c3)), closes [#1785](https://github.com/carrick-tools/carrick/issues/1785)

## [0.3.104](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.103...carrick-v0.3.104) (2026-10-03)


### Bug Fixes

* **findings:** a method mismatch with an unheld call site is a candidate ([#1802](https://github.com/carrick-tools/carrick/issues/1802)) ([3eafd6c](https://github.com/carrick-tools/carrick/commit/3eafd6c1407ae6cc03a0b95c8dcd8cfb801fa75e))
* **scanner:** a call of an imported helper reaches the route the helper's body requests ([#1800](https://github.com/carrick-tools/carrick/issues/1800)) ([ae70988](https://github.com/carrick-tools/carrick/commit/ae7098869e00f1be38d7ad69aa18d82c4f52a980))
* **sidecar:** a body of bytes on either side of an http pair is not judged as a JSON shape ([#1797](https://github.com/carrick-tools/carrick/issues/1797)) ([2e689cb](https://github.com/carrick-tools/carrick/commit/2e689cbaa95376f773113eef70d8392452a7ed78))
* **sidecar:** a service with no tsconfig of its own is typed under the nearest one above it ([#1788](https://github.com/carrick-tools/carrick/issues/1788)) ([6437299](https://github.com/carrick-tools/carrick/commit/6437299f856766bc625a883947c07901deb31985)), closes [#1776](https://github.com/carrick-tools/carrick/issues/1776)

## [0.3.103](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.102...carrick-v0.3.103) (2026-10-03)


### Features

* **scanner:** stamp the build's commit on every index blob as scanner_build ([#1772](https://github.com/carrick-tools/carrick/issues/1772)) ([027662f](https://github.com/carrick-tools/carrick/commit/027662f539fa6cb283a62ae03293e5e9f9d07461)), closes [#1739](https://github.com/carrick-tools/carrick/issues/1739)


### Bug Fixes

* **detect:** list packages loaded by require() and import() in the detection imports ([#1758](https://github.com/carrick-tools/carrick/issues/1758)) ([b282907](https://github.com/carrick-tools/carrick/commit/b282907bd1731358d9bd3748cd4e9ae4230b373c))
* **engine:** join located GraphQL consumer types after document rows are placed ([#1756](https://github.com/carrick-tools/carrick/issues/1756)) ([2d9d85c](https://github.com/carrick-tools/carrick/commit/2d9d85cfa9bc9dba8585542aa086b24e3d903392)), closes [#1728](https://github.com/carrick-tools/carrick/issues/1728)
* **engine:** replay detection and guidance for a service that stored no file answers ([#1751](https://github.com/carrick-tools/carrick/issues/1751)) ([233397d](https://github.com/carrick-tools/carrick/commit/233397d7774d8ec4a5abbac1ab975d577a177035)), closes [#1746](https://github.com/carrick-tools/carrick/issues/1746)
* **findings:** a type mismatch whose consumer row is not held is a candidate ([#1755](https://github.com/carrick-tools/carrick/issues/1755)) ([2ee53e3](https://github.com/carrick-tools/carrick/commit/2ee53e330477f3233beb1038decd651a00f4c92a))
* **graphql:** a row at a call that executes a typed document serves the field's declared result type ([#1778](https://github.com/carrick-tools/carrick/issues/1778)) ([0e411f7](https://github.com/carrick-tools/carrick/commit/0e411f7ffe06bfcf7dd8188f1ce41c50c7a1d76d))
* **scanner:** a client a getter builds once into a module let is a library receiver ([#1799](https://github.com/carrick-tools/carrick/issues/1799)) ([590d814](https://github.com/carrick-tools/carrick/commit/590d8149bebad449d6cc17988391e923d4bfd6d7))
* **sidecar:** a consumer's stated body read outranks the model's type symbol ([#1784](https://github.com/carrick-tools/carrick/issues/1784)) ([e375b85](https://github.com/carrick-tools/carrick/commit/e375b85147c03be49a9e4abd43d47c8e3fe90a49))
* **sidecar:** a GraphQL consumer's __typename is supplied by the server ([#1769](https://github.com/carrick-tools/carrick/issues/1769)) ([d5e2d43](https://github.com/carrick-tools/carrick/commit/d5e2d430f64ccb983168f0607ceb00ca225c0e5f)), closes [#1759](https://github.com/carrick-tools/carrick/issues/1759)
* **sidecar:** a literal anchor's type names are read where the text was printed ([#1792](https://github.com/carrick-tools/carrick/issues/1792)) ([e33f387](https://github.com/carrick-tools/carrick/commit/e33f38789e882d5aea136f5aeb83447c124b2188)), closes [#1774](https://github.com/carrick-tools/carrick/issues/1774)
* **sidecar:** keep a dependency read as library origin after the project is edited ([#1738](https://github.com/carrick-tools/carrick/issues/1738)) ([730034d](https://github.com/carrick-tools/carrick/commit/730034ddfac30075f8033c5f476278e11cf61dc7)), closes [#1731](https://github.com/carrick-tools/carrick/issues/1731)
* **sidecar:** never rewrite a scanned repo's file in the capture repair ([#1744](https://github.com/carrick-tools/carrick/issues/1744)) ([fec77df](https://github.com/carrick-tools/carrick/commit/fec77df2484c2f48ff86a86a852b98345b275ac8)), closes [#1742](https://github.com/carrick-tools/carrick/issues/1742)
* **sidecar:** place declarations for sources outside rootDir inside the stub ([#1771](https://github.com/carrick-tools/carrick/issues/1771)) ([d1fdd3a](https://github.com/carrick-tools/carrick/commit/d1fdd3a308bf5e1d1655f6cffa31b387ede2fbb7)), closes [#1770](https://github.com/carrick-tools/carrick/issues/1770)
* **sidecar:** publish a mapped response, not the row it was mapped from ([#1747](https://github.com/carrick-tools/carrick/issues/1747)) ([b3438dd](https://github.com/carrick-tools/carrick/commit/b3438dd7c78566839025f8dbc69e6e3d2fc456dc))
* **sidecar:** route every file write and delete through one guard ([#1777](https://github.com/carrick-tools/carrick/issues/1777)) ([00a90e4](https://github.com/carrick-tools/carrick/commit/00a90e451a8c0ede8837fe0d74327452404fb3d5)), closes [#1748](https://github.com/carrick-tools/carrick/issues/1748)
* **sidecar:** the capture places an infer anchor on a type node its span covers exactly ([#1791](https://github.com/carrick-tools/carrick/issues/1791)) ([5019e38](https://github.com/carrick-tools/carrick/commit/5019e38fca5839bc56b9b4f87b8c87e2c80283af)), closes [#1775](https://github.com/carrick-tools/carrick/issues/1775)
* **types:** a declared unknown member leaves a typed contract, not an unknown row ([#1763](https://github.com/carrick-tools/carrick/issues/1763)) ([26d957b](https://github.com/carrick-tools/carrick/commit/26d957bdcb1a17225dc116016d7120568dd955d1)), closes [#1752](https://github.com/carrick-tools/carrick/issues/1752)


### Documentation

* a release PR with a release-guard FAIL is not marked ready or merged ([#1743](https://github.com/carrick-tools/carrick/issues/1743)) ([021879c](https://github.com/carrick-tools/carrick/commit/021879cdb5bf7c5d557e26429afe685cbc743d12))

## [0.3.102](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.101...carrick-v0.3.102) (2026-10-02)


### Features

* **scanner:** ask the library store for registry packages' claims and state library rows ([#1664](https://github.com/carrick-tools/carrick/issues/1664)) ([#1713](https://github.com/carrick-tools/carrick/issues/1713)) ([61a167c](https://github.com/carrick-tools/carrick/commit/61a167c1eef6628df54d1a68e34664361e31d668))
* **scanner:** send a Deno workspace's public npm packages to the library store ([#1720](https://github.com/carrick-tools/carrick/issues/1720)) ([#1723](https://github.com/carrick-tools/carrick/issues/1723)) ([10e3c82](https://github.com/carrick-tools/carrick/commit/10e3c82739f804ebf0d83289d0931f29e07e980d))


### Bug Fixes

* **engine:** a PR shows no endpoint delta against an index another scanner version wrote ([#1712](https://github.com/carrick-tools/carrick/issues/1712)) ([#1714](https://github.com/carrick-tools/carrick/issues/1714)) ([a53e9b3](https://github.com/carrick-tools/carrick/commit/a53e9b3e63ee20523a809d15ceb57e90491cc299))
* **engine:** incremental scans keep GraphQL consumer located types ([#1726](https://github.com/carrick-tools/carrick/issues/1726)) ([8679027](https://github.com/carrick-tools/carrick/commit/8679027cadddbcede2afa07ea1daacda41772a87))
* **scanner:** send a pnpm package whose lockfile records a public tarball URL ([#1721](https://github.com/carrick-tools/carrick/issues/1721)) ([#1724](https://github.com/carrick-tools/carrick/issues/1724)) ([4362354](https://github.com/carrick-tools/carrick/commit/43623543de38264e7226d7e9d8d22623365d0496))

## [0.3.101](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.100...carrick-v0.3.101) (2026-10-02)


### Features

* **carrick-match:** names_pair, the name-scope pairing rule, run from the cloud's vectors ([#1663](https://github.com/carrick-tools/carrick/issues/1663)) ([#1708](https://github.com/carrick-tools/carrick/issues/1708)) ([18540d9](https://github.com/carrick-tools/carrick/commit/18540d9c37471fbe23663c8f09bad1bb3f6c2e31))
* **scanner:** a member read only tested contests no message-role receiver ([#1690](https://github.com/carrick-tools/carrick/issues/1690)) ([#1703](https://github.com/carrick-tools/carrick/issues/1703)) ([abaffca](https://github.com/carrick-tools/carrick/commit/abaffca4b1359a2392a48a32decf86a5e87bcd11))
* **scanner:** a receiver that is one of a few makers' instances is read as the set ([#1689](https://github.com/carrick-tools/carrick/issues/1689)) ([#1706](https://github.com/carrick-tools/carrick/issues/1706)) ([92bfd01](https://github.com/carrick-tools/carrick/commit/92bfd016c74a4e94b0e33ffd4a48d27fc770017d))
* **scanner:** broker, socket and in-process rows from verified library claims ([#1662](https://github.com/carrick-tools/carrick/issues/1662)) ([#1710](https://github.com/carrick-tools/carrick/issues/1710)) ([0e17ae1](https://github.com/carrick-tools/carrick/commit/0e17ae132ccd8e12579ac1019e25d708aa5e6117))
* **scanner:** class-field library receivers written in any method ([#1686](https://github.com/carrick-tools/carrick/issues/1686)) ([8293b5f](https://github.com/carrick-tools/carrick/commit/8293b5f5f86ebab1d17b4b9e8242efcb29c1c410))
* **scanner:** socket and pub/sub rows pair only where their name scope allows ([#1663](https://github.com/carrick-tools/carrick/issues/1663)) ([#1711](https://github.com/carrick-tools/carrick/issues/1711)) ([2017f01](https://github.com/carrick-tools/carrick/commit/2017f01d48a6b43b9b2a4e47632d34f2d8d09b9d))
* **scanner:** the receiver core for message roles ([#1675](https://github.com/carrick-tools/carrick/issues/1675)) ([7ed1ec0](https://github.com/carrick-tools/carrick/commit/7ed1ec065fd5666525868f5e60d3ff30128723b2))
* **scanner:** value flow for library operation names through the service's own code ([#1562](https://github.com/carrick-tools/carrick/issues/1562)) ([#1698](https://github.com/carrick-tools/carrick/issues/1698)) ([781afeb](https://github.com/carrick-tools/carrick/commit/781afeb153bd0525cd2e5b439ab040947b0041bc)), closes [#1616](https://github.com/carrick-tools/carrick/issues/1616)
* **sidecar:** the surface lister, released as an artifact the cloud pins ([#1660](https://github.com/carrick-tools/carrick/issues/1660)) ([#1683](https://github.com/carrick-tools/carrick/issues/1683)) ([648297a](https://github.com/carrick-tools/carrick/commit/648297a4d1a7d9b6905a097358e6d495faa65aa6))
* **sidecar:** verify_library_claims for message roles ([#1659](https://github.com/carrick-tools/carrick/issues/1659)) ([#1677](https://github.com/carrick-tools/carrick/issues/1677)) ([6e313d0](https://github.com/carrick-tools/carrick/commit/6e313d04b563ea0131de5e7a733aff97174cad67))
* **sidecar:** verify_library_claims to contract amendment 2 ([#1679](https://github.com/carrick-tools/carrick/issues/1679)) ([#1688](https://github.com/carrick-tools/carrick/issues/1688)) ([8d5f123](https://github.com/carrick-tools/carrick/commit/8d5f1234ea55909439ee9ad9db0802effdea9128))


### Bug Fixes

* **local:** read the latest stored generation at an unchanged commit; end a wait's notice when the wait is over ([#1681](https://github.com/carrick-tools/carrick/issues/1681)) ([f3c8399](https://github.com/carrick-tools/carrick/commit/f3c8399839f326be097ac12825a437125f8e55a9))
* **scanner:** hold back the injected-fetch rule until [#1601](https://github.com/carrick-tools/carrick/issues/1601) lands ([#1717](https://github.com/carrick-tools/carrick/issues/1717)) ([57e0ca7](https://github.com/carrick-tools/carrick/commit/57e0ca7ca2e750881950d2424e1ec0276834262b)), closes [#1562](https://github.com/carrick-tools/carrick/issues/1562)
* **sidecar:** strict D2 fails closed on an unreadable rest and on conditional siblings ([#1687](https://github.com/carrick-tools/carrick/issues/1687)) ([#1701](https://github.com/carrick-tools/carrick/issues/1701)) ([46cb722](https://github.com/carrick-tools/carrick/commit/46cb722ffba594b8fa46478c4ce54fe6a0a02dc7))
* **sidecar:** the surface lister reads every field as the verifier does, at generic defaults, with stable text ([#1696](https://github.com/carrick-tools/carrick/issues/1696)) ([#1700](https://github.com/carrick-tools/carrick/issues/1700)) ([bfb38d5](https://github.com/carrick-tools/carrick/commit/bfb38d52ca435d6fef0f466e59080fc8177045ba))

## [0.3.100](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.99...carrick-v0.3.100) (2026-10-01)


### Bug Fixes

* non-HTTP row sources, provenance and lines; one fact/candidate rule ([#1647](https://github.com/carrick-tools/carrick/issues/1647)) ([bad1669](https://github.com/carrick-tools/carrick/commit/bad1669c1667bb7690f61b2f331d2bcc5b823547))
* **scanner:** read a binding by its scope, never by its name alone ([#1657](https://github.com/carrick-tools/carrick/issues/1657)) ([6e555f4](https://github.com/carrick-tools/carrick/commit/6e555f4c3300fb39d2ea7d06a015d7d7b8bd3658))

## [0.3.99](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.98...carrick-v0.3.99) (2026-09-30)


### Bug Fixes

* **init:** ask for one scaffold call with every repo in `repos` ([#1614](https://github.com/carrick-tools/carrick/issues/1614)) ([d61ced6](https://github.com/carrick-tools/carrick/commit/d61ced60d0a9c91d2a15abad941b6c4e8a6d0753))
* **scanner:** wrapper_call_method no longer reads a GET from a spread or a payload bag ([#1625](https://github.com/carrick-tools/carrick/issues/1625)) ([8318b2f](https://github.com/carrick-tools/carrick/commit/8318b2f531c0839d14dbcfe6ee81adfb8dbe4462))
* **sidecar:** follow a bundled symbol through the barrel it is named from ([#1623](https://github.com/carrick-tools/carrick/issues/1623)) ([03e0550](https://github.com/carrick-tools/carrick/commit/03e0550186b8839ff8be16dfd476c67029652e3f))
* **sidecar:** resolve each import in its file's own module format ([#1628](https://github.com/carrick-tools/carrick/issues/1628)) ([f46ddf6](https://github.com/carrick-tools/carrick/commit/f46ddf64358b3bb1c61a1a4f3f55e4727efa7b83))
* **sidecar:** type a solution tsconfig's service under the project that includes it ([#1622](https://github.com/carrick-tools/carrick/issues/1622)) ([fae4b54](https://github.com/carrick-tools/carrick/commit/fae4b54876c7f56552f15e804a5d5c72d84f8424))

## [0.3.98](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.97...carrick-v0.3.98) (2026-09-30)


### Features

* **cli:** split remove (this folder) from uninstall (this machine), each behind a typed answer ([#1581](https://github.com/carrick-tools/carrick/issues/1581)) ([333bba4](https://github.com/carrick-tools/carrick/commit/333bba4453d8d72f1ff2400394a54ffba7be597d)), closes [#1573](https://github.com/carrick-tools/carrick/issues/1573)
* **scanner:** read a library client instance imported from another module ([#1568](https://github.com/carrick-tools/carrick/issues/1568)) ([#1591](https://github.com/carrick-tools/carrick/issues/1591)) ([681d4c1](https://github.com/carrick-tools/carrick/commit/681d4c17e6aa200c57c5d007a3a11288f4393ba8))
* **scanner:** read calls through library clients with verified client semantics ([#1571](https://github.com/carrick-tools/carrick/issues/1571)) ([77b81c1](https://github.com/carrick-tools/carrick/commit/77b81c14b8da8edf816d6b0e0658ec26652b8dd9))
* **sidecar:** verify_client_semantics checks library claims against declarations ([#1567](https://github.com/carrick-tools/carrick/issues/1567)) ([a2181e0](https://github.com/carrick-tools/carrick/commit/a2181e09e30c8e36402990a6fb2250ba773d6bab))


### Bug Fixes

* **cli:** --help opens with the agreed headline and lists doctor and remove ([#1575](https://github.com/carrick-tools/carrick/issues/1575)) ([28c3c32](https://github.com/carrick-tools/carrick/commit/28c3c32856dc25485cf24c282723bb8fb4dfa99a))
* **init:** commit_missing names git fetch then carrick refresh; CLI copy sweep ([#1579](https://github.com/carrick-tools/carrick/issues/1579)) ([9ac8d38](https://github.com/carrick-tools/carrick/commit/9ac8d38b85c2d709e2f5f8fe6a97964f29498a1d))
* **scanner:** a client-semantics re-ask keeps the stored detection's lists ([#1610](https://github.com/carrick-tools/carrick/issues/1610)) ([f928717](https://github.com/carrick-tools/carrick/commit/f92871760dae06736aa0229437741a92ff34e6c0)), closes [#1606](https://github.com/carrick-tools/carrick/issues/1606)
* **sidecar:** a client-semantics claim ignores what the service declares for a package ([#1586](https://github.com/carrick-tools/carrick/issues/1586)) ([04bca0c](https://github.com/carrick-tools/carrick/commit/04bca0c775ec70e9ddcdb6bfe36a9130a05dd3f7))

## [0.3.97](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.96...carrick-v0.3.97) (2026-09-29)


### Features

* **scanner:** request summaries — state calls through clients from the client's source ([#1565](https://github.com/carrick-tools/carrick/issues/1565)) ([62faeb9](https://github.com/carrick-tools/carrick/commit/62faeb92e0271d1520f5434eb0d025d8536e2f23))


### Bug Fixes

* **npm,vscode:** package descriptions follow the canonical pitch ([#1549](https://github.com/carrick-tools/carrick/issues/1549)) ([3440ee8](https://github.com/carrick-tools/carrick/commit/3440ee83538e71c34a45029d4ac27bf7242bffae))


### Documentation

* **readme:** make both READMEs a front page, and say cross-service ([#1552](https://github.com/carrick-tools/carrick/issues/1552)) ([765a5d6](https://github.com/carrick-tools/carrick/commit/765a5d6c26387b41f98b889c886bbe657e611904))
* security policy with a reporting address ([#1553](https://github.com/carrick-tools/carrick/issues/1553)) ([9a5f1fc](https://github.com/carrick-tools/carrick/commit/9a5f1fcf3ddb19975a64cec47cf791658dc734fa))


### CI/CD

* pin third-party actions to commit SHAs, read-only token by default ([#1554](https://github.com/carrick-tools/carrick/issues/1554)) ([cdc2fc4](https://github.com/carrick-tools/carrick/commit/cdc2fc4e5bf5770d45f0dbdfb65c64c831594164))

## [0.3.96](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.95...carrick-v0.3.96) (2026-09-28)


### Bug Fixes

* **action:** Marketplace description, README opening and badge follow the canonical pitch ([#1547](https://github.com/carrick-tools/carrick/issues/1547)) ([aba67f7](https://github.com/carrick-tools/carrick/commit/aba67f7f442c6a03c018ee70ccf17f9f4da6dd10))

## [0.3.95](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.94...carrick-v0.3.95) (2026-09-27)


### Features

* directory listing manifests for the MCP Registry, Glama and the Claude Code plugin marketplace ([#1543](https://github.com/carrick-tools/carrick/issues/1543)) ([94cd868](https://github.com/carrick-tools/carrick/commit/94cd86878756e3418bd96b43e734e506622a9f01))


### Bug Fixes

* **action:** Marketplace description says what Carrick gives the agent ([#1546](https://github.com/carrick-tools/carrick/issues/1546)) ([a7e4709](https://github.com/carrick-tools/carrick/commit/a7e47090503ad7f7d31ea5cdc392ec0334b36c1f))
* **plugin:** the plugin and marketplace manifests carry 0.3.94 ([#1544](https://github.com/carrick-tools/carrick/issues/1544)) ([1f12db7](https://github.com/carrick-tools/carrick/commit/1f12db7e958325192ef4c88947ae87387ad354bb))

## [0.3.94](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.93...carrick-v0.3.94) (2026-09-27)


### Features

* **sidecar:** report a producer type wider than what its handler returns as its own verdict class ([#1539](https://github.com/carrick-tools/carrick/issues/1539)) ([9326cb3](https://github.com/carrick-tools/carrick/commit/9326cb3126f104f92a8cb13cbe178ca7f1c8aaf6))


### Bug Fixes

* **findings:** a retyped pair names where the consumer reads, not its generated alias ([#1540](https://github.com/carrick-tools/carrick/issues/1540)) ([9a9a014](https://github.com/carrick-tools/carrick/commit/9a9a01401e1ec4021b2cfe84795d6b80799565be)), closes [#1517](https://github.com/carrick-tools/carrick/issues/1517)
* **pr:** decide another scanner's main copy from its rows on the files a PR left alone ([#1536](https://github.com/carrick-tools/carrick/issues/1536)) ([0afdc53](https://github.com/carrick-tools/carrick/commit/0afdc5349bd94b715488be070a21d67094a4dd2e))

## [0.3.93](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.92...carrick-v0.3.93) (2026-09-26)


### Features

* **init:** ask about the repos beside this one, list every action before one Go ahead, and copy hooks into each repo ([#1528](https://github.com/carrick-tools/carrick/issues/1528)) ([58486c5](https://github.com/carrick-tools/carrick/commit/58486c51d758e200c1f6ffca661306f2de913859))


### Bug Fixes

* **findings:** a PR run never calls a risk main already has introduced ([#1525](https://github.com/carrick-tools/carrick/issues/1525)) ([552ac1c](https://github.com/carrick-tools/carrick/commit/552ac1c75de8698519c3fb0996ebcc37d6bfc994))
* **pubsub:** withdraw model pub/sub rows that call into an in-process wrapper ([#1513](https://github.com/carrick-tools/carrick/issues/1513)) ([#1524](https://github.com/carrick-tools/carrick/issues/1524)) ([7c7d196](https://github.com/carrick-tools/carrick/commit/7c7d19681ce16800b0f52abb639a51efe939e1ee))
* **sidecar:** the retype check no longer reads a null member as unknown ([#1514](https://github.com/carrick-tools/carrick/issues/1514)) ([#1518](https://github.com/carrick-tools/carrick/issues/1518)) ([8141a37](https://github.com/carrick-tools/carrick/commit/8141a37bee6469c24d55b9ef026fe37344d89f83))

## [0.3.92](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.91...carrick-v0.3.92) (2026-09-25)


### Features

* **cli:** carrick logout revokes its own key on the server ([#1487](https://github.com/carrick-tools/carrick/issues/1487)) ([#1500](https://github.com/carrick-tools/carrick/issues/1500)) ([c281ec5](https://github.com/carrick-tools/carrick/commit/c281ec5a496a78f81b418452fba02754ef7c637f))
* **index:** declare how many repos a carrick index run covers ([#1496](https://github.com/carrick-tools/carrick/issues/1496)) ([93ccd4a](https://github.com/carrick-tools/carrick/commit/93ccd4a5fd29f94b92a14e13df5afe8c06531341))

## [0.3.91](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.90...carrick-v0.3.91) (2026-09-25)


### Features

* **findings:** mark each PR finding with whether main already had it ([#1507](https://github.com/carrick-tools/carrick/issues/1507)) ([bcd7537](https://github.com/carrick-tools/carrick/commit/bcd7537b0c97ea316e592a55c6fe84c50337e647))
* **init:** project pick list, name-derived slug, tidy summary and a quieter connect step ([#1497](https://github.com/carrick-tools/carrick/issues/1497)) ([a4cd149](https://github.com/carrick-tools/carrick/commit/a4cd149854aa6dfa96895bb633a36a134927a204))
* **sidecar:** judge an untyped consumer call by retyping it with the producer's response ([#1492](https://github.com/carrick-tools/carrick/issues/1492)) ([465d669](https://github.com/carrick-tools/carrick/commit/465d669a4021acac9232c1fa091f8ce4665f0352))


### Bug Fixes

* **dispatch:** advise an operations block only where a request's operation is selected ([#1502](https://github.com/carrick-tools/carrick/issues/1502)) ([7039820](https://github.com/carrick-tools/carrick/commit/70398203b0c58a7ca10ec959ee5c191c7149a135))
* **local:** a laptop index stores type verdicts for pairs it can see ([#1503](https://github.com/carrick-tools/carrick/issues/1503)) ([36140c3](https://github.com/carrick-tools/carrick/commit/36140c384e013eba97d90ef6c6560337dae4db99))
* **login:** styled loopback callback page, answered after the code exchange ([#1499](https://github.com/carrick-tools/carrick/issues/1499)) ([74dd3dc](https://github.com/carrick-tools/carrick/commit/74dd3dcb3fb9c9e85cc12556c4f621ba359525b7))
* **scanner:** a span-less row whose line names its verb keeps its method ([#1506](https://github.com/carrick-tools/carrick/issues/1506)) ([4a601eb](https://github.com/carrick-tools/carrick/commit/4a601eb2eefd1188431e1bfd34c8ba4c6b229be0))
* **sidecar:** read keyed body parameters, request calls and request configs as the body they send ([#1495](https://github.com/carrick-tools/carrick/issues/1495)) ([ca8c540](https://github.com/carrick-tools/carrick/commit/ca8c5404501a78b6775d1018fef790967d5f02ae))
* **sidecar:** the retype check judges a fetch body read ([#1493](https://github.com/carrick-tools/carrick/issues/1493)) ([#1505](https://github.com/carrick-tools/carrick/issues/1505)) ([fab0d81](https://github.com/carrick-tools/carrick/commit/fab0d818c3ff2587668ba87d9acd1af8a628bb8f))

## [0.3.90](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.89...carrick-v0.3.90) (2026-09-24)


### Bug Fixes

* **cli:** point docs links at the page that holds each topic ([#1483](https://github.com/carrick-tools/carrick/issues/1483)) ([e063d7c](https://github.com/carrick-tools/carrick/commit/e063d7c6c21f705524e7479aed03f4f11e3ea33a))
* **scan:** a limit the cloud enforces never stops a scan ([#1486](https://github.com/carrick-tools/carrick/issues/1486)) ([66aa168](https://github.com/carrick-tools/carrick/commit/66aa168437733fa754210bc4f9dd821fcbe7d925))

## [0.3.89](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.88...carrick-v0.3.89) (2026-09-22)


### Features

* **cli:** say what the wait will be before it starts ([#1461](https://github.com/carrick-tools/carrick/issues/1461)) ([fbae9f7](https://github.com/carrick-tools/carrick/commit/fbae9f7dbcdb81b539f2fea2ec1a86402ee396b7))
* **scan:** report a panic to the run log and to the cloud before it unwinds ([#1476](https://github.com/carrick-tools/carrick/issues/1476)) ([945caa7](https://github.com/carrick-tools/carrick/commit/945caa74835217e898086c4ff0b3c09b7d870b69))


### Bug Fixes

* **cloud:** print a refusal the cloud stated without a connection error in front of it ([#1474](https://github.com/carrick-tools/carrick/issues/1474)) ([b0eb627](https://github.com/carrick-tools/carrick/commit/b0eb6271bc3b198093e071e334a6e31e7fe49e91)), closes [#1471](https://github.com/carrick-tools/carrick/issues/1471)
* **cloud:** send an end-of-run marker twice, and say so when both attempts fail ([#1477](https://github.com/carrick-tools/carrick/issues/1477)) ([5ea5196](https://github.com/carrick-tools/carrick/commit/5ea51962a38d9eb3e40e9d1f0d5543623d1be8c7))
* **scan:** ship an interrupted run's log with the marker that says it stopped ([#1478](https://github.com/carrick-tools/carrick/issues/1478)) ([be3c3d4](https://github.com/carrick-tools/carrick/commit/be3c3d4b7bbaa2ed1744b60389dfab1b15ff3711))
* **sidecar:** let a signal reach the wait on a capture frame ([#1475](https://github.com/carrick-tools/carrick/issues/1475)) ([9ec59a7](https://github.com/carrick-tools/carrick/commit/9ec59a72754ed72bb8a3f5cc5966e5b8d1b4cc6f)), closes [#1387](https://github.com/carrick-tools/carrick/issues/1387)


### Documentation

* **local-mode:** a candidate can be this scan's own model answer, and status reads once per job ([#1480](https://github.com/carrick-tools/carrick/issues/1480)) ([31b7148](https://github.com/carrick-tools/carrick/commit/31b71489e0a509bd272d7a92426408e1bcdc049a)), closes [#1469](https://github.com/carrick-tools/carrick/issues/1469)
* **local-mode:** name resume and status as network readers, and this scan's model answers as candidates ([#1468](https://github.com/carrick-tools/carrick/issues/1468)) ([cc7b8cf](https://github.com/carrick-tools/carrick/commit/cc7b8cf220b2f5c9a0522066062620873aa0a4f1)), closes [#1467](https://github.com/carrick-tools/carrick/issues/1467)
* **local-mode:** say what carrick index sends to the cloud ([#1466](https://github.com/carrick-tools/carrick/issues/1466)) ([40bd12e](https://github.com/carrick-tools/carrick/commit/40bd12e608679c621f79fc20cc25ae92d8db4264)), closes [#1465](https://github.com/carrick-tools/carrick/issues/1465)

## [0.3.88](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.87...carrick-v0.3.88) (2026-09-22)


### Bug Fixes

* **boundary:** one definition for "routes without a response type" ([#1457](https://github.com/carrick-tools/carrick/issues/1457)) ([044c2ec](https://github.com/carrick-tools/carrick/commit/044c2ecc577bdea80272c6213decbc73714e8b79)), closes [#1449](https://github.com/carrick-tools/carrick/issues/1449)
* **init:** read status before re-reading the workspace ([#1459](https://github.com/carrick-tools/carrick/issues/1459)) ([d33aa35](https://github.com/carrick-tools/carrick/commit/d33aa3566a32fe0d260f090dbca5fc7209f1cebe))
* **join:** keep a route nothing states at its own line, not the call it borrowed ([#1451](https://github.com/carrick-tools/carrick/issues/1451)) ([0f50725](https://github.com/carrick-tools/carrick/commit/0f507254584dea571812ffb031a66192d5b5dcf2))


### CI/CD

* run the CLI end to end on every release pull request ([#1456](https://github.com/carrick-tools/carrick/issues/1456)) ([6e37fe3](https://github.com/carrick-tools/carrick/commit/6e37fe38840251898649e7450de34ca8273e876c))

## [0.3.87](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.86...carrick-v0.3.87) (2026-09-21)


### Bug Fixes

* **check:** state the re-check block even when nothing was re-checked ([#1435](https://github.com/carrick-tools/carrick/issues/1435)) ([eeef118](https://github.com/carrick-tools/carrick/commit/eeef11856d362e8eb8e46d5f15b9d3e55f9e9149)), closes [#1374](https://github.com/carrick-tools/carrick/issues/1374)
* **consumers:** classify the model's row at a call through a client method ([#1422](https://github.com/carrick-tools/carrick/issues/1422)) ([562d2e9](https://github.com/carrick-tools/carrick/commit/562d2e97a92c0a2e0f4f5507cc4c08fb2f0006c0))
* **consumers:** read the verb of a call through a declaration where it is written ([#1427](https://github.com/carrick-tools/carrick/issues/1427)) ([332fbf3](https://github.com/carrick-tools/carrick/commit/332fbf3afc70c91ca39d5b564fcac876fe944462)), closes [#1384](https://github.com/carrick-tools/carrick/issues/1384)
* **consumers:** state the call a literal base and a path write, with no model row ([#1434](https://github.com/carrick-tools/carrick/issues/1434)) ([ec3dd9c](https://github.com/carrick-tools/carrick/commit/ec3dd9c5fe565ef72e88fa8d96b02616ddb324cf))
* **index:** pass a SIGTERM on to the scan the build is waiting on ([#1440](https://github.com/carrick-tools/carrick/issues/1440)) ([1c6e55f](https://github.com/carrick-tools/carrick/commit/1c6e55f36632afcd1315eed9b84b2e9b925b143c))
* **init:** say where the hosted read has got to on a clock, and in a pipe ([#1439](https://github.com/carrick-tools/carrick/issues/1439)) ([39e819e](https://github.com/carrick-tools/carrick/commit/39e819ead6325318c9318e1801bd4e4fcf742730)), closes [#1373](https://github.com/carrick-tools/carrick/issues/1373)
* **sidecar:** an alias the stub cannot resolve answers the top type it is ([#1445](https://github.com/carrick-tools/carrick/issues/1445)) ([67e6d57](https://github.com/carrick-tools/carrick/commit/67e6d5777fdb69642a5f13de34521c491f472d43)), closes [#1444](https://github.com/carrick-tools/carrick/issues/1444)
* **sidecar:** repair an emitted declaration whose import does not resolve ([#1443](https://github.com/carrick-tools/carrick/issues/1443)) ([06d9737](https://github.com/carrick-tools/carrick/commit/06d9737969d6a99ca4f7893f680d68126a922503))
* **types:** ask the capture about every alias, not the ones v1 labelled ([#1442](https://github.com/carrick-tools/carrick/issues/1442)) ([92670c0](https://github.com/carrick-tools/carrick/commit/92670c0cee65dd8e1ca5c1e6e2e548acaa5feda2)), closes [#1441](https://github.com/carrick-tools/carrick/issues/1441) [#449](https://github.com/carrick-tools/carrick/issues/449) [#1438](https://github.com/carrick-tools/carrick/issues/1438)
* **types:** decide library origin from the program, and read a synthesised member ([#1436](https://github.com/carrick-tools/carrick/issues/1436)) ([96d5186](https://github.com/carrick-tools/carrick/commit/96d5186db75e4e53aefa440e7a1fd183ea1340ea))


### Documentation

* **skills:** read the pair's status, and the rows the lexical floor held back ([#1432](https://github.com/carrick-tools/carrick/issues/1432)) ([197b7cc](https://github.com/carrick-tools/carrick/commit/197b7ccf3733c635805a152db1a5675af2b2b329))

## [0.3.86](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.85...carrick-v0.3.86) (2026-09-21)


### Bug Fixes

* **consumers:** say whether a row is the request or a call through a wrapper ([#1405](https://github.com/carrick-tools/carrick/issues/1405)) ([f9a7ea0](https://github.com/carrick-tools/carrick/commit/f9a7ea0cfc7227c7ede81299a3d275880176c6be)), closes [#1385](https://github.com/carrick-tools/carrick/issues/1385)
* **graphql:** follow a named resolver through the aliases the repo declares ([#1415](https://github.com/carrick-tools/carrick/issues/1415)) ([b6b5be2](https://github.com/carrick-tools/carrick/commit/b6b5be20dfe011f815c743322afe33013fd2a59c))
* **graphql:** follow a named resolver to the function it binds ([#1410](https://github.com/carrick-tools/carrick/issues/1410)) ([ae766d8](https://github.com/carrick-tools/carrick/commit/ae766d84a41fd3762e4a4d54c538a706c0526f06)), closes [#1294](https://github.com/carrick-tools/carrick/issues/1294)
* **routes:** ask a file-based route for the payload the model located ([#1426](https://github.com/carrick-tools/carrick/issues/1426)) ([a3729e5](https://github.com/carrick-tools/carrick/commit/a3729e5c8d423225498f5f0804491090b91d878f)), closes [#1420](https://github.com/carrick-tools/carrick/issues/1420) [#807](https://github.com/carrick-tools/carrick/issues/807)
* **scan-health:** print the cloud's own refusal sentence, once per run ([#1417](https://github.com/carrick-tools/carrick/issues/1417)) ([750a898](https://github.com/carrick-tools/carrick/commit/750a8984c97cba3fd1a16c4bc63c15d8e00f126b))
* **sidecar:** read a response init object as init when its status is a variable ([#1418](https://github.com/carrick-tools/carrick/issues/1418)) ([25e376a](https://github.com/carrick-tools/carrick/commit/25e376a386267cf7e998e31a4af3b05b63c7472a))
* **types:** resolve a type's import specifier with the one resolver ([#1423](https://github.com/carrick-tools/carrick/issues/1423)) ([a876802](https://github.com/carrick-tools/carrick/commit/a87680268e8bb2534caf6127f129b06b0f43127f))


### CI/CD

* **plugin:** resolve the yarn leg's platform pins against packages packed from the same commit ([#1407](https://github.com/carrick-tools/carrick/issues/1407)) ([8e14815](https://github.com/carrick-tools/carrick/commit/8e1481536e511f5bf2124784f4c8f5bc787d503e)), closes [#1406](https://github.com/carrick-tools/carrick/issues/1406)

## [0.3.85](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.84...carrick-v0.3.85) (2026-09-21)


### Features

* **cli:** leave no older global carrick on PATH behind an npx run ([#1392](https://github.com/carrick-tools/carrick/issues/1392)) ([92c20a1](https://github.com/carrick-tools/carrick/commit/92c20a11fe3f9910a45032d691dc4a2986ee6b06))


### Bug Fixes

* **cli:** stay for the scan and pass the signal on to it ([#1399](https://github.com/carrick-tools/carrick/issues/1399)) ([f920340](https://github.com/carrick-tools/carrick/commit/f920340900951f474735d1212cb344330421a363))
* **consumers:** fold the setup line and the body read into the request they belong to ([#1383](https://github.com/carrick-tools/carrick/issues/1383)) ([2e60e04](https://github.com/carrick-tools/carrick/commit/2e60e0472fdf5f15fd00d8b15a7f9ad37998fd3e))
* **join:** fold a route row with no site of its own onto the row that states it ([#1401](https://github.com/carrick-tools/carrick/issues/1401)) ([8cb8adb](https://github.com/carrick-tools/carrick/commit/8cb8adbf14b7edc738130e3ed2cbd39ef9ed46e1))
* **scan:** let a signal reach a pass, and never panic on a print ([#1390](https://github.com/carrick-tools/carrick/issues/1390)) ([0adffd5](https://github.com/carrick-tools/carrick/commit/0adffd582f18daa8245869ac1835724b8ac543bc))
* **scan:** report an interruption within a budget, and ship no log for a scan that never opened ([#1378](https://github.com/carrick-tools/carrick/issues/1378)) ([e34f011](https://github.com/carrick-tools/carrick/commit/e34f011b7a27e43c4ae200b36e8782cafb8bed60)), closes [#1235](https://github.com/carrick-tools/carrick/issues/1235) [#1370](https://github.com/carrick-tools/carrick/issues/1370)
* **sidecar:** a body read is a floor for a consumer payload, not a ceiling ([#1389](https://github.com/carrick-tools/carrick/issues/1389)) ([8a71edd](https://github.com/carrick-tools/carrick/commit/8a71eddcb2eb7b05523131a70cadff1fbff4409c)), closes [#1382](https://github.com/carrick-tools/carrick/issues/1382)
* **sidecar:** a projection of a call result is not the response it states ([#1381](https://github.com/carrick-tools/carrick/issues/1381)) ([cc1991b](https://github.com/carrick-tools/carrick/commit/cc1991bc7658154a7fcd1a84d8969252bbba5954)), closes [#1375](https://github.com/carrick-tools/carrick/issues/1375)
* **sidecar:** a result carrier is not the payload it carries ([#1393](https://github.com/carrick-tools/carrick/issues/1393)) ([d8093ff](https://github.com/carrick-tools/carrick/commit/d8093ff7644e38e7ace356f4d8e5eee1483e84b7))
* **sidecar:** one member that did not resolve no longer discards the type ([#1396](https://github.com/carrick-tools/carrick/issues/1396)) ([337d395](https://github.com/carrick-tools/carrick/commit/337d39542edce0e8f832456dfa9e45a3c6369a61)), closes [#1377](https://github.com/carrick-tools/carrick/issues/1377)
* **skills:** the census receipt states what a no-intent function was searched on ([#1380](https://github.com/carrick-tools/carrick/issues/1380)) ([8fd28ad](https://github.com/carrick-tools/carrick/commit/8fd28adaa49824693013fe84618b1fa16d4f00f5))

## [0.3.84](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.83...carrick-v0.3.84) (2026-09-20)


### Features

* **seams:** give a compat verdict a channel for what is not a mismatch ([#1356](https://github.com/carrick-tools/carrick/issues/1356)) ([b77da6a](https://github.com/carrick-tools/carrick/commit/b77da6a9fc63703053dff6ea0abc331c304ca66d))


### Bug Fixes

* **init:** nine first-run rough edges on a folder of repos, and a shorter session start ([#1366](https://github.com/carrick-tools/carrick/issues/1366)) ([9724bc2](https://github.com/carrick-tools/carrick/commit/9724bc2144dc473ea4c7df9c0b4e924adb52ae2e))
* **sidecar:** a manifest alias no request reached reaches the surface, and one broken line stops decaying the rest ([#1360](https://github.com/carrick-tools/carrick/issues/1360)) ([b282a15](https://github.com/carrick-tools/carrick/commit/b282a158885ab8832aa15d7bb731fdd363f43625))

## [0.3.83](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.82...carrick-v0.3.83) (2026-09-20)


### Features

* **hooks:** carry the reuse nudge to Codex, one turn late ([#1339](https://github.com/carrick-tools/carrick/issues/1339)) ([d4f3dd5](https://github.com/carrick-tools/carrick/commit/d4f3dd5cb164698181e41cec6dba962d42d63b5f))
* **hooks:** name a task's new functions once, at the end of it ([#1336](https://github.com/carrick-tools/carrick/issues/1336)) ([757d203](https://github.com/carrick-tools/carrick/commit/757d203db7358af0c7f9d7c0e886e5ded9a805c0))
* **init:** keep the repo selection, and say when an install is a version behind ([#1354](https://github.com/carrick-tools/carrick/issues/1354)) ([b036084](https://github.com/carrick-tools/carrick/commit/b03608435ad34dff38c9eec789e60c462df48d98))
* **init:** pick the repos first, and write nothing until the proposal is accepted ([#1347](https://github.com/carrick-tools/carrick/issues/1347)) ([b916aa5](https://github.com/carrick-tools/carrick/commit/b916aa53c06e5c5d34f569046a0510f2d9af1720)), closes [#1338](https://github.com/carrick-tools/carrick/issues/1338)
* **sidecar:** name the drifting fields, and judge http pairs on the JSON wire form ([#1340](https://github.com/carrick-tools/carrick/issues/1340)) ([0c79119](https://github.com/carrick-tools/carrick/commit/0c791190be8d595414de187fed7bcbe24cd26d31))


### Bug Fixes

* **call-graph:** record call edges through require bindings ([#1355](https://github.com/carrick-tools/carrick/issues/1355)) ([7a15f98](https://github.com/carrick-tools/carrick/commit/7a15f9839d2690bec4146858606cbeb591c364c8)), closes [#1348](https://github.com/carrick-tools/carrick/issues/1348)


### Documentation

* **skills:** class every row the tool returned, and read what the answer carries ([#1351](https://github.com/carrick-tools/carrick/issues/1351)) ([f9ffc2a](https://github.com/carrick-tools/carrick/commit/f9ffc2a6cd4e725fa476133faf11934e8c9305e2)), closes [#1349](https://github.com/carrick-tools/carrick/issues/1349)

## [0.3.82](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.81...carrick-v0.3.82) (2026-09-19)


### Features

* **cli:** count a route by what the index can serve, and name what it holds ([#1323](https://github.com/carrick-tools/carrick/issues/1323)) ([4862694](https://github.com/carrick-tools/carrick/commit/48626943718d9350e84788e7b79778bac344f4aa))
* **init:** install the four index task skills ([#1328](https://github.com/carrick-tools/carrick/issues/1328)) ([9a542d6](https://github.com/carrick-tools/carrick/commit/9a542d67777f5646a7fb0ab2ec0ea08c2d383c89))


### Bug Fixes

* **init:** the drift skill classes an unresolved verdict and an unjudged pair ([#1329](https://github.com/carrick-tools/carrick/issues/1329)) ([855359a](https://github.com/carrick-tools/carrick/commit/855359ae7ecdc0a69731948baaa6af1ac289231e)), closes [#1327](https://github.com/carrick-tools/carrick/issues/1327)
* **resume:** collect a stopped job's answers instead of abandoning them ([#1322](https://github.com/carrick-tools/carrick/issues/1322)) ([f0d7600](https://github.com/carrick-tools/carrick/commit/f0d7600c7eba1ede6a5c7d45c1798d13fbf91104)), closes [#1319](https://github.com/carrick-tools/carrick/issues/1319)
* **resume:** find a job the local record lost, and skip one whose repo moved ([#1325](https://github.com/carrick-tools/carrick/issues/1325)) ([7b34d51](https://github.com/carrick-tools/carrick/commit/7b34d51d252ac62f794b71231fd930502d55cf05)), closes [#1320](https://github.com/carrick-tools/carrick/issues/1320)

## [0.3.81](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.80...carrick-v0.3.81) (2026-09-17)


### Features

* **cli:** render a build of the index instead of logging it ([#1316](https://github.com/carrick-tools/carrick/issues/1316)) ([2e4dd99](https://github.com/carrick-tools/carrick/commit/2e4dd991e8f61a0fd86e3215603a9db881fbc5ae))

## [0.3.80](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.79...carrick-v0.3.80) (2026-09-17)


### Bug Fixes

* **action:** prepare every service the pre-flight checks, not the scan root ([#1313](https://github.com/carrick-tools/carrick/issues/1313)) ([041710d](https://github.com/carrick-tools/carrick/commit/041710d9a8347e855235d59e30fec97dbd890e64))

## [0.3.79](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.78...carrick-v0.3.79) (2026-09-17)


### Bug Fixes

* **preflight:** refuse a missing mapping only when something imports through it (carrick[#1301](https://github.com/carrick-tools/carrick/issues/1301)) ([#1310](https://github.com/carrick-tools/carrick/issues/1310)) ([07f279a](https://github.com/carrick-tools/carrick/commit/07f279a0d2b456ca1f9002bdfdfecfbad325dfc2))
* **sidecar:** ask the compiler, not the path, whether a declaration is an installed dependency (carrick[#1264](https://github.com/carrick-tools/carrick/issues/1264)) ([#1303](https://github.com/carrick-tools/carrick/issues/1303)) ([1e541be](https://github.com/carrick-tools/carrick/commit/1e541be6e7a70b1a784e242692ded95e99fddc84))
* **storage:** force a re-index when the run sent files to the analyzer ([#1308](https://github.com/carrick-tools/carrick/issues/1308)) ([2fa713b](https://github.com/carrick-tools/carrick/commit/2fa713b7aa9a00922f58d83746e68ba4bf896b25))


### Documentation

* **engine:** put the new helper above the upload loop's own doc block ([#1311](https://github.com/carrick-tools/carrick/issues/1311)) ([1a063c1](https://github.com/carrick-tools/carrick/commit/1a063c172e6aa5504fb281907c1baddf4a846e65)), closes [#1306](https://github.com/carrick-tools/carrick/issues/1306)


### CI/CD

* **dogfood:** install the sidecar's dependencies before the scan so pre-flight does not refuse our own checkout (carrick[#1304](https://github.com/carrick-tools/carrick/issues/1304)) ([#1307](https://github.com/carrick-tools/carrick/issues/1307)) ([7895040](https://github.com/carrick-tools/carrick/commit/78950407004151bd59d295afa85f13d971e97a6e))
* **release:** author the release PR with a contributor's token so its runs are not parked (carrick[#1270](https://github.com/carrick-tools/carrick/issues/1270)) ([#1302](https://github.com/carrick-tools/carrick/issues/1302)) ([5fad22c](https://github.com/carrick-tools/carrick/commit/5fad22cb3d6d0667c666723ce59359f6095b8f9e))

## [0.3.78](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.77...carrick-v0.3.78) (2026-09-17)


### Features

* **graphql:** anchor a code-first field's type request at its resolver function ([#1292](https://github.com/carrick-tools/carrick/issues/1292)) ([434fdf2](https://github.com/carrick-tools/carrick/commit/434fdf22fd50fb3b2e125363752bd2663032bb93)), closes [#1256](https://github.com/carrick-tools/carrick/issues/1256)
* **preflight:** refuse a scan of an unprepared checkout ([#1293](https://github.com/carrick-tools/carrick/issues/1293)) ([cca78ba](https://github.com/carrick-tools/carrick/commit/cca78ba46de3d161a9d94715b92817ed4534e86b))


### Bug Fixes

* **call-graph:** cut the undeclared-alias line to what a reader acts on ([#1284](https://github.com/carrick-tools/carrick/issues/1284)) ([3408c14](https://github.com/carrick-tools/carrick/commit/3408c14ef7471a7013fb961371c37b3392c0346a)), closes [#1273](https://github.com/carrick-tools/carrick/issues/1273)
* **call-graph:** report the mapping's target, not one import's file ([#1296](https://github.com/carrick-tools/carrick/issues/1296)) ([1d3d780](https://github.com/carrick-tools/carrick/commit/1d3d780371dbfd1ddd57bfe2292e85e726831a9f)), closes [#1273](https://github.com/carrick-tools/carrick/issues/1273)
* **orchestrator:** join a model route row that prefixed the path it registers (carrick[#1288](https://github.com/carrick-tools/carrick/issues/1288)) ([#1297](https://github.com/carrick-tools/carrick/issues/1297)) ([59c86a2](https://github.com/carrick-tools/carrick/commit/59c86a27cc21e66d03aff85fd410001f6230f748))
* **sidecar:** give each capture its own surface entry file (carrick[#1046](https://github.com/carrick-tools/carrick/issues/1046)) ([#1280](https://github.com/carrick-tools/carrick/issues/1280)) ([9d1fcf5](https://github.com/carrick-tools/carrick/commit/9d1fcf593c3c9a48c70b7ca0d61cd9dcaee5c68e)), closes [#1069](https://github.com/carrick-tools/carrick/issues/1069)

## [0.3.77](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.76...carrick-v0.3.77) (2026-09-17)


### Bug Fixes

* **call-graph:** cut the missing-mapping line to what a reader acts on ([#1278](https://github.com/carrick-tools/carrick/issues/1278)) ([b232988](https://github.com/carrick-tools/carrick/commit/b232988a162171dbbb0e40d8c634a9cb9b3d078b)), closes [#1273](https://github.com/carrick-tools/carrick/issues/1273)
* **call-graph:** name the config mapping whose target is not on disk ([#1275](https://github.com/carrick-tools/carrick/issues/1275)) ([64151c9](https://github.com/carrick-tools/carrick/commit/64151c916d5db01d22bfa81c6f0f64c262aab604)), closes [#1273](https://github.com/carrick-tools/carrick/issues/1273) [#1254](https://github.com/carrick-tools/carrick/issues/1254)
* **local-mode:** say when a scan did not move what an agent reads ([#1272](https://github.com/carrick-tools/carrick/issues/1272)) ([4db4c7f](https://github.com/carrick-tools/carrick/commit/4db4c7fe76bfbb69cf6b76243ff8b9a6245aa6c9))
* **local:** say when --dispatch hands nothing over ([#1261](https://github.com/carrick-tools/carrick/issues/1261)) ([1f86911](https://github.com/carrick-tools/carrick/commit/1f869118abecfcd5294ee68f7a3ff86592835a6d))
* **resume:** close the scan a superseded run opened (carrick[#1262](https://github.com/carrick-tools/carrick/issues/1262)) ([#1276](https://github.com/carrick-tools/carrick/issues/1276)) ([ec87f17](https://github.com/carrick-tools/carrick/commit/ec87f174f9112cc20fbc2571e5d538c10249388a))
* **sidecar:** name the npm package that declares a type on a Deno project (carrick[#1260](https://github.com/carrick-tools/carrick/issues/1260)) ([#1269](https://github.com/carrick-tools/carrick/issues/1269)) ([026a4c9](https://github.com/carrick-tools/carrick/commit/026a4c95f7f41476c8687cb247866c1c45279b84))


### CI/CD

* **release:** make a stranded release recoverable by workflow_dispatch ([#1263](https://github.com/carrick-tools/carrick/issues/1263)) ([c9af233](https://github.com/carrick-tools/carrick/commit/c9af2330b3a6a54a4ee05166bc7678cf1bc89cd5))

## [0.3.76](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.75...carrick-v0.3.76) (2026-09-17)


### Bug Fixes

* **dispatch:** carry the scan id on the job submission the cloud validates it by (carrick[#1257](https://github.com/carrick-tools/carrick/issues/1257)) ([#1258](https://github.com/carrick-tools/carrick/issues/1258)) ([c5ff2b6](https://github.com/carrick-tools/carrick/commit/c5ff2b62936c441d2e2d2ffa233efe413372148b))
* **graphql:** analyse code-first schema modules and serve fields at their resolvers ([#1206](https://github.com/carrick-tools/carrick/issues/1206)) ([0706fd2](https://github.com/carrick-tools/carrick/commit/0706fd277f2ee45e25510e0ee72f7a1c95b5b4ba)), closes [#1157](https://github.com/carrick-tools/carrick/issues/1157)

## [0.3.75](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.74...carrick-v0.3.75) (2026-09-16)


### Features

* **dispatch:** hand a scan's prompts to Carrick Cloud, and collect them later (carrick[#1229](https://github.com/carrick-tools/carrick/issues/1229)) ([#1243](https://github.com/carrick-tools/carrick/issues/1243)) ([089bf49](https://github.com/carrick-tools/carrick/commit/089bf49bb72a453b188e4c2dfd72980a188e987a))

## [0.3.74](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.73...carrick-v0.3.74) (2026-09-16)


### Features

* **agent:** fingerprint every analyze-file prompt in the run log ([#1220](https://github.com/carrick-tools/carrick/issues/1220)) ([#1225](https://github.com/carrick-tools/carrick/issues/1225)) ([dc45419](https://github.com/carrick-tools/carrick/commit/dc45419333b70af3e7f789527551e7bf99451b88))
* **agent:** send X-Carrick-Service on prompt-lambda calls ([#1230](https://github.com/carrick-tools/carrick/issues/1230)) ([8e39e96](https://github.com/carrick-tools/carrick/commit/8e39e96da530a08ec853358982090689ecda743c))


### Bug Fixes

* **cache:** key the analysis cache on content, not on where the scan ran ([#1233](https://github.com/carrick-tools/carrick/issues/1233)) ([f447218](https://github.com/carrick-tools/carrick/commit/f447218a9516d40a5fec531a0ff6ad486d82a05b))
* **cli:** stop printing our inference cost to the customer's terminal ([#1237](https://github.com/carrick-tools/carrick/issues/1237)) ([d2e9195](https://github.com/carrick-tools/carrick/commit/d2e919594eca314d7c6427943a91dfb24b45dc66)), closes [#1236](https://github.com/carrick-tools/carrick/issues/1236)
* **limiter:** restore a route's concurrency after a quiet spell ([#1226](https://github.com/carrick-tools/carrick/issues/1226)) ([649052b](https://github.com/carrick-tools/carrick/commit/649052b02b6c83b77d7476cfa07c78b71b82662a))


### CI/CD

* ratchet guard against our inference cost in customer-facing strings ([#1241](https://github.com/carrick-tools/carrick/issues/1241)) ([178bea2](https://github.com/carrick-tools/carrick/commit/178bea267afb2c1c370b77f4815d4732ea4b8010))

## [0.3.73](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.72...carrick-v0.3.73) (2026-09-15)


### Features

* **graphql:** carry each call row's schema binding in the index ([#1195](https://github.com/carrick-tools/carrick/issues/1195)) ([b516312](https://github.com/carrick-tools/carrick/commit/b516312e64867721e460385b56a1a3641334e058)), closes [#1134](https://github.com/carrick-tools/carrick/issues/1134)
* **graphql:** serve SDL argument lists as request rows (carrick[#1158](https://github.com/carrick-tools/carrick/issues/1158)) ([#1207](https://github.com/carrick-tools/carrick/issues/1207)) ([d9d2eb6](https://github.com/carrick-tools/carrick/commit/d9d2eb68c0f654e205c548dbfe54e7a63a0659f7))
* **index:** count repeat calls on the folded call edge (carrick[#1159](https://github.com/carrick-tools/carrick/issues/1159) item 1) ([#1202](https://github.com/carrick-tools/carrick/issues/1202)) ([51606f2](https://github.com/carrick-tools/carrick/commit/51606f27cdbf3cede8f477bcefb09f79d2f54831))
* **index:** place each route's handler function on its endpoint row (cloud[#948](https://github.com/carrick-tools/carrick/issues/948)) ([#1201](https://github.com/carrick-tools/carrick/issues/1201)) ([d33d6a4](https://github.com/carrick-tools/carrick/commit/d33d6a4bdeb776a2446193dda2dd357fde5b644f))
* **types:** bump the capture artifact schema to 2 for 0.3.73 ([#1216](https://github.com/carrick-tools/carrick/issues/1216)) ([8bbb6a7](https://github.com/carrick-tools/carrick/commit/8bbb6a7bf643c4635c025a84bbdc45f91af982dc))


### Bug Fixes

* **call-graph:** record a JSX element as a call to the component it renders ([#1149](https://github.com/carrick-tools/carrick/issues/1149)) ([#1170](https://github.com/carrick-tools/carrick/issues/1170)) ([7a7e4c5](https://github.com/carrick-tools/carrick/commit/7a7e4c5b3dbe1dc05dac6cb2873cffb7ba127df0))
* **call-graph:** resolve calls through an imported module-scope instance ([#1147](https://github.com/carrick-tools/carrick/issues/1147)) ([#1168](https://github.com/carrick-tools/carrick/issues/1168)) ([99c18b0](https://github.com/carrick-tools/carrick/commit/99c18b051d021180df57dce20f7cca8213b8da46))
* **engine:** scrub machine paths at the upload boundary ([#1215](https://github.com/carrick-tools/carrick/issues/1215)) ([d9b3614](https://github.com/carrick-tools/carrick/commit/d9b3614e5bc4ecd621b62b089a747c9c895fc95c)), closes [#1204](https://github.com/carrick-tools/carrick/issues/1204)
* **engine:** strip machine paths from every served type string ([#1176](https://github.com/carrick-tools/carrick/issues/1176)) ([01dd21e](https://github.com/carrick-tools/carrick/commit/01dd21e105e4bc3e60b46ec88887d1508f384f3f)), closes [#1160](https://github.com/carrick-tools/carrick/issues/1160)
* **graphql:** attribute documents to the schema they are written against ([#1177](https://github.com/carrick-tools/carrick/issues/1177)) ([e0508b6](https://github.com/carrick-tools/carrick/commit/e0508b6ea9b4cbd4c3f67c5e9343f9374eae6b50))
* **graphql:** drop HTTP rows at call sites that execute a GraphQL document ([#1173](https://github.com/carrick-tools/carrick/issues/1173)) ([40808bb](https://github.com/carrick-tools/carrick/commit/40808bb9eb7d3f86b6ecffe13a47c89b3a7c6a24))
* **graphql:** index a compiled document's operations at the calls that execute it ([#1198](https://github.com/carrick-tools/carrick/issues/1198)) ([78c95d7](https://github.com/carrick-tools/carrick/commit/78c95d7578fe722af533562cee62b44a87e95005)), closes [#1157](https://github.com/carrick-tools/carrick/issues/1157)
* **graphql:** serve a walked schema only from a service that shows it serves one ([#1211](https://github.com/carrick-tools/carrick/issues/1211)) ([30a139c](https://github.com/carrick-tools/carrick/commit/30a139cd7248494610cde49c3140c10fd9bd8bee))
* **index:** own parameter-default calls, count bodiless routes apart, resolve SDK clients through aliases and ternaries ([#1197](https://github.com/carrick-tools/carrick/issues/1197)) ([fe10b6a](https://github.com/carrick-tools/carrick/commit/fe10b6a518f605a53c088ecd9c60916a828b1f36))
* **local:** stamp this run's row when the cloud re-indexed the same commit ([#1217](https://github.com/carrick-tools/carrick/issues/1217)) ([5981347](https://github.com/carrick-tools/carrick/commit/5981347052bbca1507914934eeee1c58d9352d9c)), closes [#1214](https://github.com/carrick-tools/carrick/issues/1214)
* **match:** serve routes registered with .all() and match them against every method ([#1178](https://github.com/carrick-tools/carrick/issues/1178)) ([e159ab9](https://github.com/carrick-tools/carrick/commit/e159ab989aabb1f9d6472e07c0d4b87ec9d8f926)), closes [#1148](https://github.com/carrick-tools/carrick/issues/1148)
* **mount-graph:** stop applying a mount prefix twice when the model copies the mount segment into a route ([#1169](https://github.com/carrick-tools/carrick/issues/1169)) ([d9a2aab](https://github.com/carrick-tools/carrick/commit/d9a2aab9a4d1adb5b047425216d008d7a904acde)), closes [#1145](https://github.com/carrick-tools/carrick/issues/1145)
* **packages:** resolve pnpm catalog: specifiers from the nearest pnpm-workspace.yaml ([#1193](https://github.com/carrick-tools/carrick/issues/1193)) ([b872966](https://github.com/carrick-tools/carrick/commit/b872966ebe8f86a101c188e6d6020ce63e79ce30)), closes [#1156](https://github.com/carrick-tools/carrick/issues/1156)
* **release:** treat npm's 409 "previously staged" as published, and wait for carrick itself ([#1143](https://github.com/carrick-tools/carrick/issues/1143)) ([095b7c1](https://github.com/carrick-tools/carrick/commit/095b7c1a4ba370b36981fd69598b941861f9dc4e)), closes [#1140](https://github.com/carrick-tools/carrick/issues/1140)
* **sidecar,engine:** do not publish capture answers that name unresolved types ([#1190](https://github.com/carrick-tools/carrick/issues/1190)) ([70131da](https://github.com/carrick-tools/carrick/commit/70131dad4b0b980157d7fd8e394b1e12999a3313))
* **sidecar:** label an any left by an unresolved import as unresolved_import ([#1181](https://github.com/carrick-tools/carrick/issues/1181)) ([509e2ae](https://github.com/carrick-tools/carrick/commit/509e2ae0dfd4b0a4b6e63c096c4580038be7b1af))
* **sidecar:** read request rows a route declares only in its handler body ([#1186](https://github.com/carrick-tools/carrick/issues/1186)) ([54f6fab](https://github.com/carrick-tools/carrick/commit/54f6fabc5e3532e81ee28a624715df75401fda87)), closes [#1166](https://github.com/carrick-tools/carrick/issues/1166) [#1162](https://github.com/carrick-tools/carrick/issues/1162)
* **sidecar:** rewrite absolute installed-package specifiers in capture stubs ([#1199](https://github.com/carrick-tools/carrick/issues/1199)) ([9917847](https://github.com/carrick-tools/carrick/commit/99178474ce11c0690c04042bf2d0f21b5a29e1a0))
* **sidecar:** stop judging consumer types that state no contract, and locate broken member chains ([#1191](https://github.com/carrick-tools/carrick/issues/1191)) ([38af1a0](https://github.com/carrick-tools/carrick/commit/38af1a08e695c4b03997f9c03cd7c9415760453d))
* **sidecar:** type a route response from every success send in its handler ([#1183](https://github.com/carrick-tools/carrick/issues/1183)) ([14f033b](https://github.com/carrick-tools/carrick/commit/14f033b0dec45154e40ff979124a780e708e0b44))
* **urls:** resolve call bases read through path consts, imported config objects and imported string consts ([#1172](https://github.com/carrick-tools/carrick/issues/1172)) ([7385ccb](https://github.com/carrick-tools/carrick/commit/7385ccb49f71744a87e8628ed102d9abe7f9995f))
* **wrappers:** resolve same-file wrapper chains with the URL in a const and the method in an options object ([#1180](https://github.com/carrick-tools/carrick/issues/1180)) ([37e6730](https://github.com/carrick-tools/carrick/commit/37e673086fbbcc3ed56756be63611596baad536a))


### CI/CD

* trigger required checks on merge_group events ([#1167](https://github.com/carrick-tools/carrick/issues/1167)) ([e3c2718](https://github.com/carrick-tools/carrick/commit/e3c271858f5318a2ffce8f36deeabb79c4812ca5))

## [0.3.72](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.71...carrick-v0.3.72) (2026-09-15)


### Bug Fixes

* **release:** make the npm publish job safe to re-run, and wait out npm's processing queue ([#1141](https://github.com/carrick-tools/carrick/issues/1141)) ([30bd354](https://github.com/carrick-tools/carrick/commit/30bd354547b2c1c5508d14ed17b2d56e42c16ace)), closes [#1140](https://github.com/carrick-tools/carrick/issues/1140)

## [0.3.71](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.70...carrick-v0.3.71) (2026-09-15)


### Features

* **agent:** adapt model-request concurrency per route and pace the gateway rate ([#1119](https://github.com/carrick-tools/carrick/issues/1119)) ([6023df3](https://github.com/carrick-tools/carrick/commit/6023df3fabe499ab38b79fadba8f6b2b9d2d8d9b))
* **engine:** report a laptop run that dies before start-scan ([#1096](https://github.com/carrick-tools/carrick/issues/1096)) ([#1111](https://github.com/carrick-tools/carrick/issues/1111)) ([b9514da](https://github.com/carrick-tools/carrick/commit/b9514dacacafcce14fc240e60cdc499d40d90b42))
* **graphql:** declare a code-first service's printed schema in graphqlSchemas ([#1114](https://github.com/carrick-tools/carrick/issues/1114)) ([dc3dcba](https://github.com/carrick-tools/carrick/commit/dc3dcbaa86f85f314a9ed9651a0b0e61cede7cfa)), closes [#1099](https://github.com/carrick-tools/carrick/issues/1099)
* laptop run log and fail marker, run-id headers, install id on the MCP config (carrick[#1063](https://github.com/carrick-tools/carrick/issues/1063), [#1052](https://github.com/carrick-tools/carrick/issues/1052), cloud[#872](https://github.com/carrick-tools/carrick/issues/872), cloud[#890](https://github.com/carrick-tools/carrick/issues/890)) ([#1094](https://github.com/carrick-tools/carrick/issues/1094)) ([4019185](https://github.com/carrick-tools/carrick/commit/4019185a665444ef389f7b186fb410f89ddadacc))


### Bug Fixes

* **agent:** sit out the cloud's analysis_in_flight wait without cutting the limit or spending an attempt ([#1131](https://github.com/carrick-tools/carrick/issues/1131)) ([#1137](https://github.com/carrick-tools/carrick/issues/1137)) ([64b23f5](https://github.com/carrick-tools/carrick/commit/64b23f5d4ef3c5cc81c0780ad17c4cc36599c1cd))
* **call-graph:** resolve path-alias imports through the repo's config ([#1104](https://github.com/carrick-tools/carrick/issues/1104)) ([#1107](https://github.com/carrick-tools/carrick/issues/1107)) ([923ee2f](https://github.com/carrick-tools/carrick/commit/923ee2f6f090fcdf8d59c888552875cd8e2e6207))
* **engine:** close a laptop scan with pending services on its final write, naming them, when the cloud reads the list ([#1130](https://github.com/carrick-tools/carrick/issues/1130)) ([0a699aa](https://github.com/carrick-tools/carrick/commit/0a699aa71fa94843026f11b7b38b864a0573fe11))
* **engine:** finish a scan when one model call is exhausted, retry what it owes, land the rest ([#1124](https://github.com/carrick-tools/carrick/issues/1124)) ([#1125](https://github.com/carrick-tools/carrick/issues/1125)) ([297a196](https://github.com/carrick-tools/carrick/commit/297a1961680a6e333ca107dec71a910be21da28f))
* **engine:** one run-wide retry budget, and keep a detection when only its guidance fails ([#1126](https://github.com/carrick-tools/carrick/issues/1126)) ([#1129](https://github.com/carrick-tools/carrick/issues/1129)) ([b600525](https://github.com/carrick-tools/carrick/commit/b600525264f9ff36c3ddf6f2b973efea04042faf))
* **engine:** pass the run's redaction to the pending-analysis fail reason ([#1127](https://github.com/carrick-tools/carrick/issues/1127)) ([6b07eeb](https://github.com/carrick-tools/carrick/commit/6b07eeb5a2ae1b604ddbf9aac3d9952f3bf7b1e0))
* **engine:** say why a run log was not uploaded, and stop the local join claiming it was ([#1097](https://github.com/carrick-tools/carrick/issues/1097)) ([e8e0dda](https://github.com/carrick-tools/carrick/commit/e8e0ddad74e3d0258ff404af51eada30930145e8)), closes [#1063](https://github.com/carrick-tools/carrick/issues/1063)
* **git-state:** a tree whose only changes are the Carrick scaffold is not dirty ([#1117](https://github.com/carrick-tools/carrick/issues/1117)) ([#1118](https://github.com/carrick-tools/carrick/issues/1118)) ([c204fc9](https://github.com/carrick-tools/carrick/commit/c204fc9a29e5295c9d75610b33748771039973f1))
* **intents:** defer callers of a failed callee and describe a shared function once ([#1080](https://github.com/carrick-tools/carrick/issues/1080)) ([#1113](https://github.com/carrick-tools/carrick/issues/1113)) ([a5400b6](https://github.com/carrick-tools/carrick/commit/a5400b62e05a554656ffc747c07c1af190940cbd))
* **logging:** a scan logs to a file of its own, and uploads only that file ([#1133](https://github.com/carrick-tools/carrick/issues/1133)) ([#1136](https://github.com/carrick-tools/carrick/issues/1136)) ([c0d0627](https://github.com/carrick-tools/carrick/commit/c0d06278c8ac24218d0b1d38c39616464cc50437))
* **logging:** redact the repo root, machine paths and the account name from uploaded logs ([#1098](https://github.com/carrick-tools/carrick/issues/1098)) ([#1116](https://github.com/carrick-tools/carrick/issues/1116)) ([1b44e88](https://github.com/carrick-tools/carrick/commit/1b44e88c0c8920d50457c91ac6cb27f565b32a88))
* **npm:** run the binary CARRICK_BIN names for every scanner command ([#1100](https://github.com/carrick-tools/carrick/issues/1100)) ([#1112](https://github.com/carrick-tools/carrick/issues/1112)) ([f92cf20](https://github.com/carrick-tools/carrick/commit/f92cf20506bbe6199fc8d6390492ee22c3908c40))
* **sidecar:** decide a coerced request schema member by member, not for the whole row ([#1110](https://github.com/carrick-tools/carrick/issues/1110)) ([0a85fd7](https://github.com/carrick-tools/carrick/commit/0a85fd731fd62be1dd67c4fe4d4a533cd8fc787f))
* **sidecar:** request rows read a validation schema's input type, not its parsed output ([#1106](https://github.com/carrick-tools/carrick/issues/1106)) ([e953f5d](https://github.com/carrick-tools/carrick/commit/e953f5d933303d973439030a61fe950ed63db4ce)), closes [#1101](https://github.com/carrick-tools/carrick/issues/1101)
* **status:** a foreground carrick index records its scan, and a Ctrl-C closes the record ([#1132](https://github.com/carrick-tools/carrick/issues/1132)) ([#1135](https://github.com/carrick-tools/carrick/issues/1135)) ([9c61a3f](https://github.com/carrick-tools/carrick/commit/9c61a3f959b8f257c5ebfdcd7dcc34eca64e547c))
* **status:** one line per scan in user terms; slow-down and retry lines reach carrick index ([#1103](https://github.com/carrick-tools/carrick/issues/1103), [#1122](https://github.com/carrick-tools/carrick/issues/1122)) ([#1123](https://github.com/carrick-tools/carrick/issues/1123)) ([574b1d1](https://github.com/carrick-tools/carrick/commit/574b1d130c2894a3a03a7e507dc2c30a50217290))


### Performance

* **engine:** discover a service once when the scan falls back to a full analysis ([#1108](https://github.com/carrick-tools/carrick/issues/1108)) ([#1120](https://github.com/carrick-tools/carrick/issues/1120)) ([b786aa0](https://github.com/carrick-tools/carrick/commit/b786aa0e0c9f59a5b0e36b7b8232c0310953e950))


### CI/CD

* **plugin:** install npm/carrick with npm install, not npm ci ([#1092](https://github.com/carrick-tools/carrick/issues/1092)) ([770bfbb](https://github.com/carrick-tools/carrick/commit/770bfbb0d922c5c4bab83378f4f8f81fed362105)), closes [#906](https://github.com/carrick-tools/carrick/issues/906) [#914](https://github.com/carrick-tools/carrick/issues/914)
* shard the Rust tests across three runners and drop coverage from the sidecar suite ([#1095](https://github.com/carrick-tools/carrick/issues/1095)) ([19a01e7](https://github.com/carrick-tools/carrick/commit/19a01e7bc18f51305b7134ae7748a565515197eb))

## [0.3.70](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.69...carrick-v0.3.70) (2026-09-15)


### Bug Fixes

* **agent:** drop the analyze-file retry the result cache always answers ([#1082](https://github.com/carrick-tools/carrick/issues/1082)) ([ff2b404](https://github.com/carrick-tools/carrick/commit/ff2b4047f968473ea8cad49eadebc0d8c4069a73)), closes [#1071](https://github.com/carrick-tools/carrick/issues/1071)
* **agent:** honour Retry-After and number attempts for the lambda's retry budget ([#1075](https://github.com/carrick-tools/carrick/issues/1075)) ([995f2c0](https://github.com/carrick-tools/carrick/commit/995f2c02af454cdec50d4558be73456118b58f57))
* **agent:** release the concurrency slot while a call waits out a retry ([#1081](https://github.com/carrick-tools/carrick/issues/1081)) ([4a3e609](https://github.com/carrick-tools/carrick/commit/4a3e6099595a4d36fcc7f1a8ede0e33243939fda)), closes [#1077](https://github.com/carrick-tools/carrick/issues/1077)
* **deps:** bump rustls to 0.23.45 for RUSTSEC-2026-0285 ([#1083](https://github.com/carrick-tools/carrick/issues/1083)) ([9579d1b](https://github.com/carrick-tools/carrick/commit/9579d1bd48c8726e9ede0ec27375f1ad70906676))
* **engine:** keep a dirty tree's cached answers for the files it did not touch ([#1085](https://github.com/carrick-tools/carrick/issues/1085)) ([6c93110](https://github.com/carrick-tools/carrick/commit/6c931104e5aeb974e13f19e3253fe316d74f2497)), closes [#1079](https://github.com/carrick-tools/carrick/issues/1079)


### Performance

* **engine:** run function intents beside file analysis, default depth 20 ([#1074](https://github.com/carrick-tools/carrick/issues/1074)) ([ef3baba](https://github.com/carrick-tools/carrick/commit/ef3babafbb2a59d0d64a8bb7b69cd1b9e7651a3d))
* **intents:** describe up to 20 functions per generate-intent request ([#1064](https://github.com/carrick-tools/carrick/issues/1064)) ([#1089](https://github.com/carrick-tools/carrick/issues/1089)) ([fd76c88](https://github.com/carrick-tools/carrick/commit/fd76c88be4f6eb2aa63e1f9142f8f693faed67e5))

## [0.3.69](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.68...carrick-v0.3.69) (2026-09-14)


### Bug Fixes

* **upload:** a lost write asks the cloud what it holds instead of ending the run ([#1068](https://github.com/carrick-tools/carrick/issues/1068)) ([aad60ee](https://github.com/carrick-tools/carrick/commit/aad60ee12867685bb29bcda2e30e2c47e50af683))


### Documentation

* **agents:** retire the grep-is-faster paragraph for the Carrick-first wording ([#1061](https://github.com/carrick-tools/carrick/issues/1061)) ([fa13cc9](https://github.com/carrick-tools/carrick/commit/fa13cc98c73402312e5cb01e7531cf4ecea21f41))

## [0.3.68](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.67...carrick-v0.3.68) (2026-09-14)


### Features

* **cli:** carrick doctor re-checks the setup a first run decided once ([#1054](https://github.com/carrick-tools/carrick/issues/1054)) ([6b12968](https://github.com/carrick-tools/carrick/commit/6b129682edf45c4b6e1932722c804682e4a8c95e))


### Bug Fixes

* **cli:** read owner/repo from any remote host, and say when none can be read ([#1059](https://github.com/carrick-tools/carrick/issues/1059)) ([237eadc](https://github.com/carrick-tools/carrick/commit/237eadc117abfcbb07aeb787aa7cf676c9e8e8b9))

## [0.3.67](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.66...carrick-v0.3.67) (2026-09-13)


### Features

* **cli:** carrick remove, the inverse of init on this machine ([#1044](https://github.com/carrick-tools/carrick/issues/1044)) ([402a5b3](https://github.com/carrick-tools/carrick/commit/402a5b36010fa2b52b53fe997f035beddd70553a))
* **local-mode:** carry the two types and the direction on a check item ([#1040](https://github.com/carrick-tools/carrick/issues/1040)) ([895ac76](https://github.com/carrick-tools/carrick/commit/895ac760d30cfde35d1b5f4463ad3fc93a7d3c7d))
* **local-mode:** re-judge an edited file against the index before it is committed ([#1050](https://github.com/carrick-tools/carrick/issues/1050)) ([094cd68](https://github.com/carrick-tools/carrick/commit/094cd68ec86accfc111c717e2248fa5f80803cc1))


### Bug Fixes

* **cli:** one line for init's hosted read, and the post-scan output batch ([#1051](https://github.com/carrick-tools/carrick/issues/1051)) ([4291ca9](https://github.com/carrick-tools/carrick/commit/4291ca9ef3ea4dc961265712f2f4f2260d89dc89))
* **cloud-storage:** upload a laptop index under the repo the scan was authorised for ([#1038](https://github.com/carrick-tools/carrick/issues/1038)) ([89a52c3](https://github.com/carrick-tools/carrick/commit/89a52c3c428021d140f78c1b42fa8e0ba03ea966))


### Performance

* **local-mode:** skip the hosted download of a project nothing changed in ([#1045](https://github.com/carrick-tools/carrick/issues/1045)) ([68b6955](https://github.com/carrick-tools/carrick/commit/68b6955714279eb30d952973758b7ca21ffaa09b))

## [0.3.66](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.65...carrick-v0.3.66) (2026-09-13)


### Features

* **cli:** init prints one line per thing it did ([#1030](https://github.com/carrick-tools/carrick/issues/1030)) ([c19b9c7](https://github.com/carrick-tools/carrick/commit/c19b9c772374641d072925291d2b00ec2e477598)), closes [#1026](https://github.com/carrick-tools/carrick/issues/1026)


### Bug Fixes

* **sidecar:** publish the json body, never the Response wrapper ([#1027](https://github.com/carrick-tools/carrick/issues/1027)) ([4f858b7](https://github.com/carrick-tools/carrick/commit/4f858b70c94eeb29764979d48476627cdd34dadc)), closes [#1017](https://github.com/carrick-tools/carrick/issues/1017)

## [0.3.65](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.64...carrick-v0.3.65) (2026-09-13)


### Bug Fixes

* **init:** the already-indexed branch reads the hosted index into .carrick/ ([#1021](https://github.com/carrick-tools/carrick/issues/1021)) ([59fe3e8](https://github.com/carrick-tools/carrick/commit/59fe3e8faa0907e820853ee72fda0fbde8155d73))

## [0.3.64](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.63...carrick-v0.3.64) (2026-09-13)


### Features

* **local:** carrick index always infers, and --infer is refused ([#1015](https://github.com/carrick-tools/carrick/issues/1015)) ([11e06bd](https://github.com/carrick-tools/carrick/commit/11e06bd1a4be8fab605aef84c269fbca02463f2e)), closes [#1008](https://github.com/carrick-tools/carrick/issues/1008)


### Bug Fixes

* **local:** finish the drift filter, the fold key and the published status ([#1019](https://github.com/carrick-tools/carrick/issues/1019)) ([7203550](https://github.com/carrick-tools/carrick/commit/7203550cb5abd1f731c6fdc9755cfee8b6f37c35)), closes [#1007](https://github.com/carrick-tools/carrick/issues/1007)
* the first ten minutes after a paid scan ([#1007](https://github.com/carrick-tools/carrick/issues/1007)), the silent editor after an upgrade ([#1009](https://github.com/carrick-tools/carrick/issues/1009)), and the rolled-log crash ([#936](https://github.com/carrick-tools/carrick/issues/936)) ([#1016](https://github.com/carrick-tools/carrick/issues/1016)) ([0e6c2e4](https://github.com/carrick-tools/carrick/commit/0e6c2e4aeab97bcf9b2971d251d2fa17851d785f))

## [0.3.63](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.62...carrick-v0.3.63) (2026-09-12)


### Features

* **cli:** init places the repos itself, and stops ordering a scan CI already ran ([#1000](https://github.com/carrick-tools/carrick/issues/1000)) ([cb319bf](https://github.com/carrick-tools/carrick/commit/cb319bf91884c2e34f6d5104be6a13f70c97cd30))
* **cli:** say what a paid scan cost, and keep saying it ([#1006](https://github.com/carrick-tools/carrick/issues/1006)) ([29307fc](https://github.com/carrick-tools/carrick/commit/29307fcf78b5af3e5dd366a87ecb75ac4c37ee92))
* **cli:** start a scan that outlives the shell, and say where it got to ([#1003](https://github.com/carrick-tools/carrick/issues/1003)) ([56e6f25](https://github.com/carrick-tools/carrick/commit/56e6f2560a99365451147afa0e4d77525027ea50))
* **scanner:** carry the manifest facts that decide application from library ([#1001](https://github.com/carrick-tools/carrick/issues/1001)) ([83f38d3](https://github.com/carrick-tools/carrick/commit/83f38d35187e093bf31def1788554852a6f29b95))


### Bug Fixes

* **cli:** resolve ssh host aliases, and name every repo that gives no identity ([#996](https://github.com/carrick-tools/carrick/issues/996)) ([ed5513d](https://github.com/carrick-tools/carrick/commit/ed5513dda7be94f062ecfcf16e30c5c7d9bf2e21))
* **cli:** say what a free pass left for the model, and attribute changes to the service that reads them ([#1002](https://github.com/carrick-tools/carrick/issues/1002)) ([1b1d910](https://github.com/carrick-tools/carrick/commit/1b1d91033409cc82d4898b703b47def1d4062fe1)), closes [#997](https://github.com/carrick-tools/carrick/issues/997)

## [0.3.62](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.61...carrick-v0.3.62) (2026-09-11)


### Features

* **cli:** init writes the service proposal, and never the config or a scan ([#988](https://github.com/carrick-tools/carrick/issues/988)) ([d6f2609](https://github.com/carrick-tools/carrick/commit/d6f260933f7acb42e39142e9595e3d17f4683016))

## [0.3.61](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.60...carrick-v0.3.61) (2026-09-11)


### Features

* **scanner:** scanner half of the first-run laptop scan ([#983](https://github.com/carrick-tools/carrick/issues/983)) ([bfc8974](https://github.com/carrick-tools/carrick/commit/bfc89741e1bf430d87cbd7f1aacd8c255cdd4e85))


### Bug Fixes

* **cli:** name the product in --help, and every command the binary takes ([#980](https://github.com/carrick-tools/carrick/issues/980)) ([f8a8272](https://github.com/carrick-tools/carrick/commit/f8a8272d0ab1b326d29fd7bf638f3ed7cdb73d6e)), closes [#976](https://github.com/carrick-tools/carrick/issues/976)
* **init:** say what repo discovery looked for and what it found ([#979](https://github.com/carrick-tools/carrick/issues/979)) ([944a623](https://github.com/carrick-tools/carrick/commit/944a6231b5a8b50033bf9f75b51eb443bc728d3c)), closes [#975](https://github.com/carrick-tools/carrick/issues/975)

## [0.3.60](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.59...carrick-v0.3.60) (2026-09-11)


### Bug Fixes

* **scanner:** record module-scope calls against the file as owner of last resort ([#970](https://github.com/carrick-tools/carrick/issues/970)) ([1127f9f](https://github.com/carrick-tools/carrick/commit/1127f9f6151bc1306ce6a8db9b01273a4ce826cc))
* **scanner:** say so when CARRICK_OUTPUT_JSON suppresses the local-storage upload ([#971](https://github.com/carrick-tools/carrick/issues/971)) ([747d968](https://github.com/carrick-tools/carrick/commit/747d9681cad429746de5dd3f1a3717faee54f47b))
* **sidecar:** read a route's validated body, never the context's response sender ([#967](https://github.com/carrick-tools/carrick/issues/967)) ([8f41686](https://github.com/carrick-tools/carrick/commit/8f416866f403e2310cf19c82013ec7cb777f8c9f))

## [0.3.59](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.58...carrick-v0.3.59) (2026-09-11)


### Features

* add CLI login and shared init derivation ([#949](https://github.com/carrick-tools/carrick/issues/949)) ([cea3122](https://github.com/carrick-tools/carrick/commit/cea3122293d29605c9dc03549430262414ecdf58))
* **cli:** verify named projects during init ([#952](https://github.com/carrick-tools/carrick/issues/952)) ([9f71c06](https://github.com/carrick-tools/carrick/commit/9f71c069c6ecac2641c66b33bc7442c2ef60d992))
* **init:** sign in, create the project, connect MCP clients, print the scaffold prompt, show scan progress ([#959](https://github.com/carrick-tools/carrick/issues/959)) ([2fb88b8](https://github.com/carrick-tools/carrick/commit/2fb88b8d53d95cbcc83a1e25b07bfe0b01dddf4c))
* **local:** replay authenticated hosted indexes ([#950](https://github.com/carrick-tools/carrick/issues/950)) ([0b800e7](https://github.com/carrick-tools/carrick/commit/0b800e75a627de7b5f0aee42f7ddc239cbcda9d5))
* read Deno workspace manifests ([#946](https://github.com/carrick-tools/carrick/issues/946)) ([b40cc66](https://github.com/carrick-tools/carrick/commit/b40cc66bf2c8f55bf3318b75d1782d42d483a71c))
* **scanner:** integrate Deno services and safe Action preparation ([#953](https://github.com/carrick-tools/carrick/issues/953)) ([a066e37](https://github.com/carrick-tools/carrick/commit/a066e3716ab6d6e433c123ca6e4a247732bb3eed))
* **sidecar:** resolve Deno imports and capture portable types ([#951](https://github.com/carrick-tools/carrick/issues/951)) ([ef73214](https://github.com/carrick-tools/carrick/commit/ef73214b1bf6f9158e9aab24ca4666bc85a8b230))


### Bug Fixes

* assign call sites to their lexical indexed owner ([#948](https://github.com/carrick-tools/carrick/issues/948)) ([b4f6f16](https://github.com/carrick-tools/carrick/commit/b4f6f16f4029b828eb728628ad7fbfe9cf10db88))
* exclude Vite artifacts from scanner discovery ([#943](https://github.com/carrick-tools/carrick/issues/943)) ([aead3ef](https://github.com/carrick-tools/carrick/commit/aead3efe0f938a0f85455aef63af1c684062c4d5))
* guard Deno roots against nested Node manifests ([#940](https://github.com/carrick-tools/carrick/issues/940)) ([1fb4fa2](https://github.com/carrick-tools/carrick/commit/1fb4fa28fbc49a54117bf9a3237f2e0810329088))
* **init:** tell each editor the truth about the extension gallery ([#916](https://github.com/carrick-tools/carrick/issues/916)) ([d867e59](https://github.com/carrick-tools/carrick/commit/d867e5986fea2f5ea2e16d46d7ad70754413aab6))
* **lsp:** underline the statement, and keep every pass's rows per file ([#924](https://github.com/carrick-tools/carrick/issues/924)) ([9a843af](https://github.com/carrick-tools/carrick/commit/9a843af65d6e5ae8c7f2b9cd9dd14272a67bb057))
* preserve optional default and rest parameter facts ([#945](https://github.com/carrick-tools/carrick/issues/945)) ([6417561](https://github.com/carrick-tools/carrick/commit/64175618c0fbf741b960bb8979310b505f094f55))
* respect class member accessibility in export facts ([#944](https://github.com/carrick-tools/carrick/issues/944)) ([1bdb8ef](https://github.com/carrick-tools/carrick/commit/1bdb8ef080faedc3b06dc8c1777fd6ef33d07abe))
* **scanner:** build the framework-detect import sample deterministically ([#958](https://github.com/carrick-tools/carrick/issues/958)) ([d4c9868](https://github.com/carrick-tools/carrick/commit/d4c986801e27de80cb7c43ec2ee26e5787ab8c5c))


### Documentation

* fold CLAUDE.md into AGENTS.md as the single canonical instruction file ([#938](https://github.com/carrick-tools/carrick/issues/938)) ([4d846fd](https://github.com/carrick-tools/carrick/commit/4d846fdf785ad2d8cf9a22ba3fc1a30418c57991))

## [0.3.58](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.57...carrick-v0.3.58) (2026-09-09)


### Features

* **plugin:** code lens on the rows the index knows something about ([#909](https://github.com/carrick-tools/carrick/issues/909)) ([f501955](https://github.com/carrick-tools/carrick/commit/f501955620e55a8c7a02895c617f239a722c1604))
* **plugin:** cross-repo go to definition, on demand and never in the way ([#905](https://github.com/carrick-tools/carrick/issues/905)) ([f9f5720](https://github.com/carrick-tools/carrick/commit/f9f57204763088902f4fe6dc71c1f308a72fe79b))
* **plugin:** put the delivery surface inside a noise budget ([#907](https://github.com/carrick-tools/carrick/issues/907)) ([880b7ee](https://github.com/carrick-tools/carrick/commit/880b7eece929fe91942dda466f512dfecdc63c43))

## [0.3.57](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.56...carrick-v0.3.57) (2026-09-09)


### Features

* **npm:** a generic LSP client probe, so an editor row starts with a command ([#898](https://github.com/carrick-tools/carrick/issues/898)) ([deca57c](https://github.com/carrick-tools/carrick/commit/deca57c2c73d5cf8096c21b94db67e4d590bb111)), closes [#854](https://github.com/carrick-tools/carrick/issues/854)
* **upload:** tell the cloud when a full scan supersedes the stored generation ([#896](https://github.com/carrick-tools/carrick/issues/896)) ([d7ecea2](https://github.com/carrick-tools/carrick/commit/d7ecea276f7b155fc8db238dd19596b6fa9a0c18))


### Bug Fixes

* **extract:** index the functions a CommonJS module assigns to its exports ([#902](https://github.com/carrick-tools/carrick/issues/902)) ([6cddefe](https://github.com/carrick-tools/carrick/commit/6cddefed9e010cf39fb6f1300a643219e864068f))


### Documentation

* **ci:** this repo's own workflow says what the sibling dispatch does now ([#903](https://github.com/carrick-tools/carrick/issues/903)) ([74e22f8](https://github.com/carrick-tools/carrick/commit/74e22f8acd5374318e32959cd0643108c886bcca)), closes [#888](https://github.com/carrick-tools/carrick/issues/888)


### CI/CD

* **plugin:** install the packed package on every platform and manager it claims ([#895](https://github.com/carrick-tools/carrick/issues/895)) ([eab387d](https://github.com/carrick-tools/carrick/commit/eab387dfc2af031c44256a1b40e06c5373188bbf)), closes [#853](https://github.com/carrick-tools/carrick/issues/853)

## [0.3.56](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.55...carrick-v0.3.56) (2026-09-09)


### Bug Fixes

* **release:** wait for the registry, and stop asking npm ci for a lockfile that cannot exist ([#892](https://github.com/carrick-tools/carrick/issues/892)) ([c99f55b](https://github.com/carrick-tools/carrick/commit/c99f55bdc87f671eabda95560429049d683cf712)), closes [#710](https://github.com/carrick-tools/carrick/issues/710)

## [0.3.55](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.54...carrick-v0.3.55) (2026-09-09)


### Bug Fixes

* **release:** regenerate the lockfile before npm ci, which cannot be correct at a release ([#891](https://github.com/carrick-tools/carrick/issues/891)) ([c86fe3d](https://github.com/carrick-tools/carrick/commit/c86fe3d095e95e202e10971c995a4640aed55e7f)), closes [#710](https://github.com/carrick-tools/carrick/issues/710)


### Documentation

* **action:** say that a full scan of an indexed commit is discarded ([#886](https://github.com/carrick-tools/carrick/issues/886)) ([cb207ce](https://github.com/carrick-tools/carrick/commit/cb207ce1d3ddb6175107295fe823cfc9fec5fb50))

## [0.3.54](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.53...carrick-v0.3.54) (2026-09-09)


### CI/CD

* **release:** package and publish the VS Code extension ([#883](https://github.com/carrick-tools/carrick/issues/883)) ([d1af332](https://github.com/carrick-tools/carrick/commit/d1af332a3c8fe85a57b340bb9daa92e707c971a7))

## [0.3.53](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.52...carrick-v0.3.53) (2026-09-09)


### Features

* **action:** a full-scan input, for when the cached answers are what is stale ([#877](https://github.com/carrick-tools/carrick/issues/877)) ([02e7016](https://github.com/carrick-tools/carrick/commit/02e701630c53ce4404c4850d3f10bd8f002f147a))


### Bug Fixes

* **release:** create the pack destination, and fail loudly when a leg builds nothing ([#876](https://github.com/carrick-tools/carrick/issues/876)) ([98b5fec](https://github.com/carrick-tools/carrick/commit/98b5fec2952ad30dfe726c64441b3f207c88b83a)), closes [#710](https://github.com/carrick-tools/carrick/issues/710)

## [0.3.52](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.51...carrick-v0.3.52) (2026-09-09)


### Features

* **dispatch:** carry a wrapper's dispatch value onto the sites that call it ([#873](https://github.com/carrick-tools/carrick/issues/873)) ([6b95883](https://github.com/carrick-tools/carrick/commit/6b958837d44e0eb337ff39ce3f863df8cb8cc04f))
* **release:** publish carrick to npm, keeping the release asset as the fallback ([#834](https://github.com/carrick-tools/carrick/issues/834)) ([753df62](https://github.com/carrick-tools/carrick/commit/753df6262ab636302213ac9c4a9de4aca80b74ef)), closes [#710](https://github.com/carrick-tools/carrick/issues/710) [#833](https://github.com/carrick-tools/carrick/issues/833)


### Bug Fixes

* **extract:** index function members of a module's exported object literal ([#862](https://github.com/carrick-tools/carrick/issues/862)) ([384cf24](https://github.com/carrick-tools/carrick/commit/384cf24783f42e8db526863ef9eef40ef437e66a))

## [0.3.51](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.50...carrick-v0.3.51) (2026-09-09)


### Features

* **dispatch:** key an operation by the request field its handler switches on ([#867](https://github.com/carrick-tools/carrick/issues/867)) ([daed5d6](https://github.com/carrick-tools/carrick/commit/daed5d628760d48954fe5760bc18548893d4859d))


### Bug Fixes

* **calls:** a call expression in a path segment is a parameter, not leftover source ([#861](https://github.com/carrick-tools/carrick/issues/861)) ([5bc3624](https://github.com/carrick-tools/carrick/commit/5bc362439d14c28a19ffef0a2852c7af369bc9fe)), closes [#829](https://github.com/carrick-tools/carrick/issues/829) [#632](https://github.com/carrick-tools/carrick/issues/632) [#647](https://github.com/carrick-tools/carrick/issues/647)
* **dispatch:** take the data_calls dispatch description from the swept snapshot ([#869](https://github.com/carrick-tools/carrick/issues/869)) ([e083e54](https://github.com/carrick-tools/carrick/commit/e083e54117f0079047d2c505f2d7381874e00d19)), closes [#831](https://github.com/carrick-tools/carrick/issues/831)
* **local:** a rewrite that changes no bytes is not a change ([#860](https://github.com/carrick-tools/carrick/issues/860)) ([c6ff15c](https://github.com/carrick-tools/carrick/commit/c6ff15c60701e8c82b2e6685d6820262fdc19c14)), closes [#857](https://github.com/carrick-tools/carrick/issues/857) [#709](https://github.com/carrick-tools/carrick/issues/709)
* **npm:** publish type declarations for the templates export ([#868](https://github.com/carrick-tools/carrick/issues/868)) ([fd281d6](https://github.com/carrick-tools/carrick/commit/fd281d6a6d0f349924a66bb21d404a5abce31d20)), closes [#845](https://github.com/carrick-tools/carrick/issues/845) [#710](https://github.com/carrick-tools/carrick/issues/710) [#832](https://github.com/carrick-tools/carrick/issues/832)
* **types:** a bare `unknown` is not a definition to publish ([#864](https://github.com/carrick-tools/carrick/issues/864)) ([26cd546](https://github.com/carrick-tools/carrick/commit/26cd54674cff7a2390d4b253aaca6a2cb096ae0c)), closes [#852](https://github.com/carrick-tools/carrick/issues/852) [#780](https://github.com/carrick-tools/carrick/issues/780) [#846](https://github.com/carrick-tools/carrick/issues/846)


### Documentation

* **plugin:** a test plan for the delivery surface ([#855](https://github.com/carrick-tools/carrick/issues/855)) ([7d92ec6](https://github.com/carrick-tools/carrick/commit/7d92ec68907310addd6258903fcc62f2bde8f7e1))
* **plugin:** fill in the install and CLI results for 0.3.50 on macOS arm64 ([#859](https://github.com/carrick-tools/carrick/issues/859)) ([472f0e6](https://github.com/carrick-tools/carrick/commit/472f0e67aecbafa9edd34562fdc3099f8ffbead3)), closes [#709](https://github.com/carrick-tools/carrick/issues/709)

## [0.3.50](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.49...carrick-v0.3.50) (2026-09-09)


### Bug Fixes

* **init:** write a hook command this machine can resolve ([#849](https://github.com/carrick-tools/carrick/issues/849)) ([4b9a724](https://github.com/carrick-tools/carrick/commit/4b9a72448cc251eba46e3e31563cca9a2d59d656)), closes [#837](https://github.com/carrick-tools/carrick/issues/837) [#838](https://github.com/carrick-tools/carrick/issues/838)
* **logging:** bound the debug log by bytes, not only by days ([#851](https://github.com/carrick-tools/carrick/issues/851)) ([6370750](https://github.com/carrick-tools/carrick/commit/6370750c0f583580494963e2c381f215a87d125a)), closes [#836](https://github.com/carrick-tools/carrick/issues/836)
* **sidecar:** find the vendored pnpm and tsc from an npm install, not only a checkout ([#841](https://github.com/carrick-tools/carrick/issues/841)) ([bccfedb](https://github.com/carrick-tools/carrick/commit/bccfedb64e83688896f26bc3a6e41248cefda439)), closes [#833](https://github.com/carrick-tools/carrick/issues/833)


### Documentation

* **smoke:** grade the headless arms on the tool the model used ([#847](https://github.com/carrick-tools/carrick/issues/847)) ([8295c13](https://github.com/carrick-tools/carrick/commit/8295c131a473efde7b574becfb54edb32df0daa4)), closes [#709](https://github.com/carrick-tools/carrick/issues/709)


### CI/CD

* draft the release PR, and build the release tarball on the PR ([#850](https://github.com/carrick-tools/carrick/issues/850)) ([ace78d7](https://github.com/carrick-tools/carrick/commit/ace78d73f35e06fb7aeac74ac9dfa5736bb28d28)), closes [#840](https://github.com/carrick-tools/carrick/issues/840)

## [0.3.49](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.48...carrick-v0.3.49) (2026-09-08)


### Features

* **npm:** one carrick package — lsp, hook and init as subcommands ([#832](https://github.com/carrick-tools/carrick/issues/832)) ([d0f2dd1](https://github.com/carrick-tools/carrick/commit/d0f2dd13ca0a4ff6493951882fb8fab0137afcc2))
* **verdicts:** carry the request and response type verdicts separately on the blob ([#835](https://github.com/carrick-tools/carrick/issues/835)) ([f1bdd71](https://github.com/carrick-tools/carrick/commit/f1bdd711e20ffff24a7285823577358d3c24b476))


### Bug Fixes

* **types:** send the sidecar ts-morph positions for span-located type requests ([#825](https://github.com/carrick-tools/carrick/issues/825)) ([3aaea1d](https://github.com/carrick-tools/carrick/commit/3aaea1d61ccdba5828762c5fd8657934959117d5))

## [0.3.48](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.47...carrick-v0.3.48) (2026-09-08)


### Bug Fixes

* **cloud-storage:** persist the verdict for a pair the check could not verify ([#817](https://github.com/carrick-tools/carrick/issues/817)) ([209aba8](https://github.com/carrick-tools/carrick/commit/209aba8a689968732827c7abe72e57f49994fd12))
* **matching:** an undeclared absolute host keeps its origin on the match key (carrick-cloud[#656](https://github.com/carrick-tools/carrick/issues/656)) ([#819](https://github.com/carrick-tools/carrick/issues/819)) ([fbf4006](https://github.com/carrick-tools/carrick/commit/fbf400683818dcbdf8886ccf30b4ffbcafd82b7c))
* **parser:** a .js file holding JSX parses ([#803](https://github.com/carrick-tools/carrick/issues/803)) ([#809](https://github.com/carrick-tools/carrick/issues/809)) ([b9cdba9](https://github.com/carrick-tools/carrick/commit/b9cdba9d76b145ef068a47f7fad60a0b87945075))
* **receiver-type:** send the sidecar ts-morph positions, not SWC byte offsets ([#812](https://github.com/carrick-tools/carrick/issues/812)) ([b6b648c](https://github.com/carrick-tools/carrick/commit/b6b648c30c1961af1c9c743b38c2b0a61e8090df))
* **routes:** a routing decorator with no argument states the empty prefix, and @Sse states a GET ([#804](https://github.com/carrick-tools/carrick/issues/804)) ([#810](https://github.com/carrick-tools/carrick/issues/810)) ([e67bd3f](https://github.com/carrick-tools/carrick/commit/e67bd3f923e9146bc4650f0b2cad11770eb56721))


### Documentation

* **fixtures:** say why llm-mocked-api declares an internal domain ([#821](https://github.com/carrick-tools/carrick/issues/821)) ([1961745](https://github.com/carrick-tools/carrick/commit/1961745a83a6e6f324028fdff2dd90036827ae11))

## [0.3.47](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.46...carrick-v0.3.47) (2026-09-08)


### Features

* **call-graph:** resolve `this.<field>.<member>()` through the class body ([#796](https://github.com/carrick-tools/carrick/issues/796)) ([4e0e2ec](https://github.com/carrick-tools/carrick/commit/4e0e2ecdadb8bd89566a7c1f279a2bfc4db29432)), closes [#782](https://github.com/carrick-tools/carrick/issues/782)
* **call-graph:** resolve a receiver whose origin is a workspace package ([#801](https://github.com/carrick-tools/carrick/issues/801)) ([1b8422d](https://github.com/carrick-tools/carrick/commit/1b8422dc64c31820e2fd0c871f8904034ffb1312)), closes [#781](https://github.com/carrick-tools/carrick/issues/781)


### Bug Fixes

* **capture:** a line-only anchor no longer reads the next declaration ([#800](https://github.com/carrick-tools/carrick/issues/800)) ([aa4b7d6](https://github.com/carrick-tools/carrick/commit/aa4b7d6d233992445e9e1ee8d074b57e06b506af)), closes [#770](https://github.com/carrick-tools/carrick/issues/770)
* **types:** mark v1's unresolved-alias placeholder so the reader can tell it from a declaration ([#799](https://github.com/carrick-tools/carrick/issues/799)) ([6488a43](https://github.com/carrick-tools/carrick/commit/6488a437ca3cac1b978b54f72d41bafb8ef02031)), closes [#780](https://github.com/carrick-tools/carrick/issues/780)

## [0.3.46](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.45...carrick-v0.3.46) (2026-09-07)


### Bug Fixes

* **sidecar:** one canonical union order, in the compiler's print too ([#775](https://github.com/carrick-tools/carrick/issues/775)) ([#791](https://github.com/carrick-tools/carrick/issues/791)) ([1eceb60](https://github.com/carrick-tools/carrick/commit/1eceb606e317cbe89920dcc523253fbe70dc1c7f))

## [0.3.45](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.44...carrick-v0.3.45) (2026-09-07)


### Bug Fixes

* **call-graph:** resolve receivers a file declares, and imports from sibling workspace packages ([#783](https://github.com/carrick-tools/carrick/issues/783)) ([065c005](https://github.com/carrick-tools/carrick/commit/065c0050c034f3f95baf20af1f591ab3bb9f8088))
* **sidecar:** a line-only anchor that resolves nothing abstains ([#779](https://github.com/carrick-tools/carrick/issues/779)) ([24690aa](https://github.com/carrick-tools/carrick/commit/24690aa887c1e9d0b95e2f95c077558c6e20efb6))
* **sidecar:** a union that read only some branches answers unknown ([#773](https://github.com/carrick-tools/carrick/issues/773)) ([91c2e62](https://github.com/carrick-tools/carrick/commit/91c2e62deb164fd38e9c519164b556aff59d0340))
* **sidecar:** canonical union order at the expansion depth backstop ([#778](https://github.com/carrick-tools/carrick/issues/778)) ([075d282](https://github.com/carrick-tools/carrick/commit/075d282eafc66dfcfa9da692e2322d4d83f5988e))


### Performance

* **engine:** build the workspace call-candidate pass once per scan ([#787](https://github.com/carrick-tools/carrick/issues/787)) ([f5aa6c1](https://github.com/carrick-tools/carrick/commit/f5aa6c17ae161e5d94e6c2ecbf02ad7f90186149)), closes [#767](https://github.com/carrick-tools/carrick/issues/767)

## [0.3.44](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.43...carrick-v0.3.44) (2026-09-07)


### Bug Fixes

* **sidecar:** a line anchor never reads the next declaration in the file ([#771](https://github.com/carrick-tools/carrick/issues/771)) ([6a71528](https://github.com/carrick-tools/carrick/commit/6a71528cc9fd351eaf308130b5a31bb54853d8e8))
* **sidecar:** anchor a stated contract on the name the source writes ([#769](https://github.com/carrick-tools/carrick/issues/769)) ([37b2e7a](https://github.com/carrick-tools/carrick/commit/37b2e7a4e3963a4cd3cf1e0adc19520cb89da6ec))


### Documentation

* **sidecar:** rewrite the protocol section from the validators ([#764](https://github.com/carrick-tools/carrick/issues/764)) ([94bc559](https://github.com/carrick-tools/carrick/commit/94bc5596061e11c208571a843a61bade8ce04267))

## [0.3.43](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.42...carrick-v0.3.43) (2026-09-07)


### Bug Fixes

* **hooks:** stop the pre-commit hook sharing one /tmp file between checkouts ([#763](https://github.com/carrick-tools/carrick/issues/763)) ([be9f14c](https://github.com/carrick-tools/carrick/commit/be9f14c6a3e08019fac11c51fdb853fdeea97efc)), closes [#740](https://github.com/carrick-tools/carrick/issues/740)
* **scanner:** a base declared with a path default is a prefix, not an origin ([#762](https://github.com/carrick-tools/carrick/issues/762)) ([e24e397](https://github.com/carrick-tools/carrick/commit/e24e3974ede9e93f694255a4b1be04130710356e)), closes [#744](https://github.com/carrick-tools/carrick/issues/744)
* **scanner:** a controller route states its handler's response, not its class ([#757](https://github.com/carrick-tools/carrick/issues/757)) ([53009cf](https://github.com/carrick-tools/carrick/commit/53009cfc413bbe28a84e16ac274b43e320ae88a8)), closes [#745](https://github.com/carrick-tools/carrick/issues/745)
* **scanner:** an SDK edge says whether its verdict compared anything (cloud[#622](https://github.com/carrick-tools/carrick/issues/622)) ([#759](https://github.com/carrick-tools/carrick/issues/759)) ([b3c91d3](https://github.com/carrick-tools/carrick/commit/b3c91d3bcb07aa8950696260bc0f913f2d2f21bd))
* **scanner:** keep three days of debug logs, and say when the day's file is large ([#754](https://github.com/carrick-tools/carrick/issues/754)) ([b4b1699](https://github.com/carrick-tools/carrick/commit/b4b16996fd760f49c47e08e5a212a29367640143))
* **scanner:** never walk into an installed node_modules ([#753](https://github.com/carrick-tools/carrick/issues/753)) ([ffa2180](https://github.com/carrick-tools/carrick/commit/ffa2180f51d2364104e3f4b2d28e242cc2dfd011))
* **scanner:** one sidecar readiness budget, honoured to the second, loud when missed ([#750](https://github.com/carrick-tools/carrick/issues/750)) ([1e21ce3](https://github.com/carrick-tools/carrick/commit/1e21ce382746bd647aec1357f22fee8fa89f4e88))
* **sidecar:** canonical union member order so a type prints one way ([#761](https://github.com/carrick-tools/carrick/issues/761)) ([94b3ef6](https://github.com/carrick-tools/carrick/commit/94b3ef6e9065b8aac1f69da4ec114132a5a0ec6c))
* **sidecar:** stop init walking every directory under the repo root ([#749](https://github.com/carrick-tools/carrick/issues/749)) ([#752](https://github.com/carrick-tools/carrick/issues/752)) ([ca32af1](https://github.com/carrick-tools/carrick/commit/ca32af1d524505a7dff37ad6851316ee9292e3b0))

## [0.3.42](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.41...carrick-v0.3.42) (2026-09-07)


### Features

* **action:** install the scanned repo's dependencies when a lockfile is present ([#721](https://github.com/carrick-tools/carrick/issues/721)) ([a9a3edd](https://github.com/carrick-tools/carrick/commit/a9a3eddcdd0a64e554cbfaad8fe6bb5cd8eaba33)), closes [#706](https://github.com/carrick-tools/carrick/issues/706)
* **findings:** state each finding's source and verdict state on the wire ([#727](https://github.com/carrick-tools/carrick/issues/727)) ([86be20f](https://github.com/carrick-tools/carrick/commit/86be20f7f13a974323afe95b0084d505b63b3cde))
* **local:** read-only facts from your disk — carrick index | status | touch | check | refresh ([#736](https://github.com/carrick-tools/carrick/issues/736)) ([4ca61fa](https://github.com/carrick-tools/carrick/commit/4ca61faff5155cdc911720d63a7f1a5881eca756))
* **scanner:** emit decorator-declared routes and env-base-plus-path calls ([#746](https://github.com/carrick-tools/carrick/issues/746)) ([6f883ba](https://github.com/carrick-tools/carrick/commit/6f883ba9b15fdcf2e6e9435daccbbd855d9f1f3b))
* **sidecar:** read the payload a route handler serialises, and say why a type is any ([#730](https://github.com/carrick-tools/carrick/issues/730)) ([21f736f](https://github.com/carrick-tools/carrick/commit/21f736f10c959ad095ae9408993c8e49822d909e))


### Bug Fixes

* **findings:** read a verdict's state from its resolution, not its bucket ([#737](https://github.com/carrick-tools/carrick/issues/737)) ([bab8369](https://github.com/carrick-tools/carrick/commit/bab83690e1ad8c530f5377c8ce87788f37548148))

## [0.3.41](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.40...carrick-v0.3.41) (2026-09-06)


### Features

* **scanner:** claim route modules by their exported handler, not their extension ([#713](https://github.com/carrick-tools/carrick/issues/713)) ([c2ef458](https://github.com/carrick-tools/carrick/commit/c2ef458616296555100c89afdfbb7c4d82774127))
* **scanner:** per-service boundary block on the index blob and in CLI output ([#716](https://github.com/carrick-tools/carrick/issues/716)) ([cfefc47](https://github.com/carrick-tools/carrick/commit/cfefc4790f5e825e8c13e3f0f1b31aa1980467f5))
* **scanner:** persist how a row was resolved, and fix the join order behind it ([#712](https://github.com/carrick-tools/carrick/issues/712)) ([c9fbff6](https://github.com/carrick-tools/carrick/commit/c9fbff6b5b9e5a734c6d250882b4d03d1f77113d))
* **sidecar:** classify bare x.verb("/lit", arg) sites by the receiver's type ([#717](https://github.com/carrick-tools/carrick/issues/717)) ([dda17e5](https://github.com/carrick-tools/carrick/commit/dda17e5f8627cf5f547b35e903e6dc99b86cb450))


### Bug Fixes

* **scanner:** key a producer's manifest type alias on its declaration site ([#720](https://github.com/carrick-tools/carrick/issues/720)) ([e29c015](https://github.com/carrick-tools/carrick/commit/e29c0150962f06ec647e4f1fe83076f32982c564)), closes [#718](https://github.com/carrick-tools/carrick/issues/718)

## [0.3.40](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.39...carrick-v0.3.40) (2026-09-05)


### Bug Fixes

* **scanner:** key a new URL call on its stated path, not the model's prefix ([#699](https://github.com/carrick-tools/carrick/issues/699)) ([bc80ef5](https://github.com/carrick-tools/carrick/commit/bc80ef5b85f9d7794d961364b75e03e987b0a8af))

## [0.3.39](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.38...carrick-v0.3.39) (2026-09-05)


### Features

* **scanner:** deterministic-primary emission and raw model cache (consolidation Phase A) ([#691](https://github.com/carrick-tools/carrick/issues/691)) ([e9d2f91](https://github.com/carrick-tools/carrick/commit/e9d2f91e2a12176341d61ab6f0610ca3cb4dcfae))

## [0.3.38](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.37...carrick-v0.3.38) (2026-09-05)


### Features

* **scanner:** index in-process event bus contracts as pub/sub rows ([#687](https://github.com/carrick-tools/carrick/issues/687)) ([84216dc](https://github.com/carrick-tools/carrick/commit/84216dce3bda5bc0acda3adebc3ae0bdd6e6de27))


### Bug Fixes

* **scan_health:** give each test its own counters ([#685](https://github.com/carrick-tools/carrick/issues/685)) ([e051db3](https://github.com/carrick-tools/carrick/commit/e051db3280aed9162853836f5483a7ea5aacb8f8)), closes [#683](https://github.com/carrick-tools/carrick/issues/683)


### Documentation

* add Carrick section to CLAUDE.md ([#684](https://github.com/carrick-tools/carrick/issues/684)) ([01e3484](https://github.com/carrick-tools/carrick/commit/01e34844681c4e9882f4fa80e53b087748527a0d))

## [0.3.37](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.36...carrick-v0.3.37) (2026-09-05)


### Bug Fixes

* **scanner:** key the SDK-edge join on the subpath a consumer imported ([#656](https://github.com/carrick-tools/carrick/issues/656)) ([#682](https://github.com/carrick-tools/carrick/issues/682)) ([aed7536](https://github.com/carrick-tools/carrick/commit/aed75369d812f21e4e918773ffc293866e340bc7))
* **scanner:** publish the members a namespace re-export names ([#679](https://github.com/carrick-tools/carrick/issues/679)) ([#681](https://github.com/carrick-tools/carrick/issues/681)) ([d61e74d](https://github.com/carrick-tools/carrick/commit/d61e74d8cd3d95d773d5d98268cf45231a404b0e))
* **scanner:** read a request whose options bag sits beside a page bag ([#675](https://github.com/carrick-tools/carrick/issues/675)) ([#677](https://github.com/carrick-tools/carrick/issues/677)) ([c2fa67b](https://github.com/carrick-tools/carrick/commit/c2fa67be50c041c6fda39fab30ed2d0b2eaec525))
* **scanner:** resolve a package entry through a nested exports condition tree ([#656](https://github.com/carrick-tools/carrick/issues/656)) ([#678](https://github.com/carrick-tools/carrick/issues/678)) ([7392c66](https://github.com/carrick-tools/carrick/commit/7392c668c9ccf65bce0f0cf4141030f01a09702e))

## [0.3.36](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.35...carrick-v0.3.36) (2026-09-04)


### Features

* **scanner:** count the client-method call sites the join could not follow ([#663](https://github.com/carrick-tools/carrick/issues/663)) ([7659b9f](https://github.com/carrick-tools/carrick/commit/7659b9faf1dd8a9a5746d585ee96e4cc1dcdd458))


### Bug Fixes

* **scanner:** read the HTTP method a route builder is given as an option ([#673](https://github.com/carrick-tools/carrick/issues/673)) ([4c98b82](https://github.com/carrick-tools/carrick/commit/4c98b8289edd755b84ca7f59a474b6ace96903fe)), closes [#665](https://github.com/carrick-tools/carrick/issues/665)
* **scanner:** resolve client members published by a sibling workspace package ([#671](https://github.com/carrick-tools/carrick/issues/671)) ([b37fc79](https://github.com/carrick-tools/carrick/commit/b37fc79a95eec782e54ed0957e1a864a786e214a))
* **socket:** follow an imported socket type alias one hop ([#674](https://github.com/carrick-tools/carrick/issues/674)) ([32c8ccc](https://github.com/carrick-tools/carrick/commit/32c8ccc2f5cebe1e9e71131f912832f66aaf8540))
* **socket:** record ops served on a custom namespace ([#668](https://github.com/carrick-tools/carrick/issues/668)) ([927c05c](https://github.com/carrick-tools/carrick/commit/927c05c0e63d3fa2cb366f3b3aef52c58466e47d))
* **socket:** resolve a same-file type alias of the socket type ([#672](https://github.com/carrick-tools/carrick/issues/672)) ([6de5782](https://github.com/carrick-tools/carrick/commit/6de57824c200f57df9e3292870974584c04d8b31))
* **socket:** resolve socket roots held on class fields ([#661](https://github.com/carrick-tools/carrick/issues/661)) ([698c2ec](https://github.com/carrick-tools/carrick/commit/698c2ec51f1fbde7945a06d827931d95b12bb54c))


### Documentation

* **socket:** state the namespace imprecision the pass accepts ([#669](https://github.com/carrick-tools/carrick/issues/669)) ([40b7e3e](https://github.com/carrick-tools/carrick/commit/40b7e3e19bf28f6a1102969abef03cd23cfc49c0))

## [0.3.35](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.34...carrick-v0.3.35) (2026-09-04)


### Bug Fixes

* **scanner:** resolve client-method call sites two import hops away and off `this` ([#657](https://github.com/carrick-tools/carrick/issues/657)) ([600e5bf](https://github.com/carrick-tools/carrick/commit/600e5bfdea3c122d60cf388d4844aa2d4e9da2d7))


### Documentation

* state the ownership boundary (agents merge and release; owner gates deploys and paid evals) ([#648](https://github.com/carrick-tools/carrick/issues/648)) ([fad0737](https://github.com/carrick-tools/carrick/commit/fad07371388c288056f8f8f2bd8e2fc8cb369a11))

## [0.3.34](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.33...carrick-v0.3.34) (2026-09-03)


### Features

* **scanner:** persist how a call's base resolves and where its type is declared ([#651](https://github.com/carrick-tools/carrick/issues/651)) ([e672919](https://github.com/carrick-tools/carrick/commit/e67291973bc588028b4cf462c48d18cd8b69316c))

## [0.3.33](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.32...carrick-v0.3.33) (2026-09-03)


### Bug Fixes

* **scanner:** key a whole-URL env-var call on the route it requests ([#644](https://github.com/carrick-tools/carrick/issues/644)) ([8d26b74](https://github.com/carrick-tools/carrick/commit/8d26b7469dd4ddb7e0ed5b85f80774fd2f101213))
* **sidecar:** run the response-payload recovery when a wrapper rule verified the transport type ([#643](https://github.com/carrick-tools/carrick/issues/643)) ([8cf89ed](https://github.com/carrick-tools/carrick/commit/8cf89ed5b7cd214b3f5621b86ea07b969e4e5679))

## [0.3.32](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.31...carrick-v0.3.32) (2026-09-03)


### Bug Fixes

* **scanner:** emit whole-URL env-var calls the extraction returned no row for ([#633](https://github.com/carrick-tools/carrick/issues/633)) ([057a517](https://github.com/carrick-tools/carrick/commit/057a517dc1cb872417d16a837a8a7ce5b283c539))
* **scanner:** index imported request members that build their URL with new URL() or state no method ([#639](https://github.com/carrick-tools/carrick/issues/639)) ([1d9ec42](https://github.com/carrick-tools/carrick/commit/1d9ec42dfadff6f4a4775019697d6eca62470b9a))
* **scanner:** judge a call target's route shape on its path, not its query string ([#634](https://github.com/carrick-tools/carrick/issues/634)) ([a6840f7](https://github.com/carrick-tools/carrick/commit/a6840f7faf794cc097c5cbdee012ab42ff576a51))
* **scanner:** resolve a base declared as a module-level string literal ([#637](https://github.com/carrick-tools/carrick/issues/637)) ([1b2843b](https://github.com/carrick-tools/carrick/commit/1b2843b0f241c84a5632d63cf5f7b3f39edffeb2))
* **sidecar:** resolve the response helper's argument when the handler's return carries no contract ([#636](https://github.com/carrick-tools/carrick/issues/636)) ([caa3b34](https://github.com/carrick-tools/carrick/commit/caa3b345f456e5a2f9d540df2f881f6e8c609c9b))

## [0.3.31](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.30...carrick-v0.3.31) (2026-09-02)


### Bug Fixes

* **scanner:** a preflight branch no longer displaces a route's default verb ([#629](https://github.com/carrick-tools/carrick/issues/629)) ([3f41265](https://github.com/carrick-tools/carrick/commit/3f41265507a25bf13d38eb5ea6164134c4093435)), closes [#628](https://github.com/carrick-tools/carrick/issues/628)

## [0.3.30](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.29...carrick-v0.3.30) (2026-09-02)


### Bug Fixes

* **scanner:** emit a resolved imported member when extraction returned no row ([#625](https://github.com/carrick-tools/carrick/issues/625)) ([9a8d07b](https://github.com/carrick-tools/carrick/commit/9a8d07b26d5fc3912bd0a6a95ffa9cf53d176448))
* **scanner:** read method guards written as a call on the member ([#624](https://github.com/carrick-tools/carrick/issues/624)) ([384c700](https://github.com/carrick-tools/carrick/commit/384c700ff46d297f41a9add7c1d72a960739d15a))

## [0.3.29](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.28...carrick-v0.3.29) (2026-09-02)


### Bug Fixes

* **scanner:** refresh the OIDC token before it expires and fail runs that lose analyzer results ([#618](https://github.com/carrick-tools/carrick/issues/618)) ([dce526b](https://github.com/carrick-tools/carrick/commit/dce526bdc2bf269badde0f0f4421d0f4dfad063b)), closes [#461](https://github.com/carrick-tools/carrick/issues/461)

## [0.3.28](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.27...carrick-v0.3.28) (2026-09-02)


### Bug Fixes

* **scanner:** read a handler's method guard so file-based routes stop emitting a phantom verb ([#601](https://github.com/carrick-tools/carrick/issues/601)) ([#611](https://github.com/carrick-tools/carrick/issues/611)) ([02703e1](https://github.com/carrick-tools/carrick/commit/02703e119a79376c4cdbcde58ae1d27adfa7a541))
* **scanner:** read the path a `new URL(path, base)` target states ([#610](https://github.com/carrick-tools/carrick/issues/610)) ([#613](https://github.com/carrick-tools/carrick/issues/613)) ([9c530ec](https://github.com/carrick-tools/carrick/commit/9c530ec97035e30720460d301b579cda7e4bb60b))
* **scanner:** stop indexing e2e harness routes as producers ([#588](https://github.com/carrick-tools/carrick/issues/588)) ([#609](https://github.com/carrick-tools/carrick/issues/609)) ([9514f64](https://github.com/carrick-tools/carrick/commit/9514f647dd283ca3315fdfb08ec5d3e08e103588))

## [0.3.27](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.26...carrick-v0.3.27) (2026-09-02)


### Bug Fixes

* **scanner:** read a call site's method and path off the client method it calls ([#603](https://github.com/carrick-tools/carrick/issues/603)) ([83d076b](https://github.com/carrick-tools/carrick/commit/83d076ba4f5719780bfc32dca90c8c24bc092384)), closes [#588](https://github.com/carrick-tools/carrick/issues/588)
* **scanner:** record a request whose whole URL is read from an env var ([#604](https://github.com/carrick-tools/carrick/issues/604)) ([74da422](https://github.com/carrick-tools/carrick/commit/74da422ddb72f3fd0c4eeafc250c3f393ee733d9)), closes [#572](https://github.com/carrick-tools/carrick/issues/572)

## [0.3.26](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.25...carrick-v0.3.26) (2026-09-01)


### Bug Fixes

* **cache:** bump CACHE_VERSION to 6 so the wrapper-call backfill reaches unchanged files ([#588](https://github.com/carrick-tools/carrick/issues/588)) ([#597](https://github.com/carrick-tools/carrick/issues/597)) ([08b120c](https://github.com/carrick-tools/carrick/commit/08b120cdfddcb6bef1175f343687061a4c1cceea))

## [0.3.25](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.24...carrick-v0.3.25) (2026-09-01)


### Bug Fixes

* **cloud-client:** follow staged get-cross-repo-data reads (carrick-cloud[#456](https://github.com/carrick-tools/carrick/issues/456)) ([#595](https://github.com/carrick-tools/carrick/issues/595)) ([f91d40a](https://github.com/carrick-tools/carrick/commit/f91d40a537ee087bb7d5fb5cec880e2026ef1cd1))

## [0.3.24](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.23...carrick-v0.3.24) (2026-09-01)


### Bug Fixes

* **scanner:** resolve same-file request-wrapper call sites ([#588](https://github.com/carrick-tools/carrick/issues/588)) ([#591](https://github.com/carrick-tools/carrick/issues/591)) ([ede633b](https://github.com/carrick-tools/carrick/commit/ede633b5514ad28b09bf7ab484316450d444b630))

## [0.3.23](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.22...carrick-v0.3.23) (2026-08-31)


### Features

* **scanner:** emit per-function retrieval tokens ([#589](https://github.com/carrick-tools/carrick/issues/589)) ([0c00da7](https://github.com/carrick-tools/carrick/commit/0c00da76c43b1810c4eeea8eb642cb206dac0fad))

## [0.3.22](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.21...carrick-v0.3.22) (2026-08-31)


### Bug Fixes

* **scanner:** class-controller route extraction - producer path guard and imported-controller resolution ([#580](https://github.com/carrick-tools/carrick/issues/580)) ([#585](https://github.com/carrick-tools/carrick/issues/585)) ([9d6a906](https://github.com/carrick-tools/carrick/commit/9d6a90673907ce03b9596cd4213aa27f23d22640))
* **scanner:** resolve callee lists from the AST, not body text ([#581](https://github.com/carrick-tools/carrick/issues/581)) ([#583](https://github.com/carrick-tools/carrick/issues/583)) ([4e545a9](https://github.com/carrick-tools/carrick/commit/4e545a93fab16180111e8636eb1392c87b6eed9b))
* **scanner:** same-named definitions in different files keep distinct rows ([#582](https://github.com/carrick-tools/carrick/issues/582)) ([#587](https://github.com/carrick-tools/carrick/issues/587)) ([17fae26](https://github.com/carrick-tools/carrick/commit/17fae263973c4d8583dbf9ceafd2cfd045bb8fad))

## [0.3.21](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.20...carrick-v0.3.21) (2026-08-26)


### Bug Fixes

* **sdk-edges:** an empty SDK join is Some(empty), not None ([#578](https://github.com/carrick-tools/carrick/issues/578)) ([277ab01](https://github.com/carrick-tools/carrick/commit/277ab01994df70058f07348781707f8517a6d138))

## [0.3.20](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.19...carrick-v0.3.20) (2026-08-26)


### Features

* **scanner:** stamp the scanner version on uploads and report an already-current index ([#576](https://github.com/carrick-tools/carrick/issues/576)) ([326f352](https://github.com/carrick-tools/carrick/commit/326f352fb015cc279cddbae05cf629ed5b532523))

## [0.3.19](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.18...carrick-v0.3.19) (2026-08-26)


### Features

* **formatter:** orphaned endpoints are informational, never a gap ([#573](https://github.com/carrick-tools/carrick/issues/573)) ([3e32f5b](https://github.com/carrick-tools/carrick/commit/3e32f5b6b16159301b94654be5291efe2db48b22))


### Bug Fixes

* **scanner:** honour declared externalDomains for literal absolute URLs ([#574](https://github.com/carrick-tools/carrick/issues/574)) ([a8fa906](https://github.com/carrick-tools/carrick/commit/a8fa906d8ad275da4b9127f5ce6c2fb44143f297))

## [0.3.18](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.17...carrick-v0.3.18) (2026-08-26)


### Bug Fixes

* **ci:** run every integration test, build the sidecar in the hook, sort walks ([#570](https://github.com/carrick-tools/carrick/issues/570)) ([8905843](https://github.com/carrick-tools/carrick/commit/890584316e3573d23b7410f0d55620347b3ecd7e))

## [0.3.17](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.16...carrick-v0.3.17) (2026-08-26)


### Features

* **scanner:** keep the raw dependency spec alongside the cleaned version ([#567](https://github.com/carrick-tools/carrick/issues/567)) ([d2e555a](https://github.com/carrick-tools/carrick/commit/d2e555a9ac287638710a66ba6cf9939a24b126f9))


### Bug Fixes

* **scanner:** read a service's package.json from its root, not the last one walked ([#569](https://github.com/carrick-tools/carrick/issues/569)) ([03c7d6b](https://github.com/carrick-tools/carrick/commit/03c7d6b258fcfe2924dcd331461df1f95ce9f3e1))

## [0.3.16](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.15...carrick-v0.3.16) (2026-08-24)


### Bug Fixes

* extract outbound calls written as verb-named object requests ([#560](https://github.com/carrick-tools/carrick/issues/560)) ([9bb924b](https://github.com/carrick-tools/carrick/commit/9bb924bc4713e8e4b9f31b6ac9ff3f93addf438f)), closes [#529](https://github.com/carrick-tools/carrick/issues/529)

## [0.3.15](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.14...carrick-v0.3.15) (2026-08-23)


### Features

* **config:** declare classification once on a shared include root ([#547](https://github.com/carrick-tools/carrick/issues/547)) ([c48c520](https://github.com/carrick-tools/carrick/commit/c48c5208a889d7d9a3e547b5c30a61d4464c5f93))


### Bug Fixes

* gate cache drop on staging, cap write retries, send payload digest ([#539](https://github.com/carrick-tools/carrick/issues/539)) ([4d577ee](https://github.com/carrick-tools/carrick/commit/4d577eecb566e644d73abea566c6bc97739a4614))
* **scanner:** carry a wrapper's fixed method to the sites that delegate to it ([#552](https://github.com/carrick-tools/carrick/issues/552)) ([951e4a2](https://github.com/carrick-tools/carrick/commit/951e4a2ac41aa50d173d3d636629aeacd98da0bd))
* **scanner:** read config-object request calls, and never match a path-less call ([#541](https://github.com/carrick-tools/carrick/issues/541)) ([1efd9e3](https://github.com/carrick-tools/carrick/commit/1efd9e3a46635bb4ceffe1b39d73efcdcb3eec1f))
* **scanner:** survive a 3k-file program in the type sidecar, and never lose types quietly ([#551](https://github.com/carrick-tools/carrick/issues/551)) ([9a3f9b9](https://github.com/carrick-tools/carrick/commit/9a3f9b9182db2725a5cb21708f3e5971fb57b885))
* **sdk:** resolve accessor-returned resources and layered SDK calls ([#546](https://github.com/carrick-tools/carrick/issues/546)) ([f12da8d](https://github.com/carrick-tools/carrick/commit/f12da8db66b88e98c7ec92d2ca8d62e9c4a0224f))
* **sidecar:** read a route's declared request contract over the located expression ([#542](https://github.com/carrick-tools/carrick/issues/542)) ([7c5c917](https://github.com/carrick-tools/carrick/commit/7c5c9176656a87b8b7cfcd4b7d7492096db0b8ed))

## [0.3.14](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.13...carrick-v0.3.14) (2026-08-23)


### Features

* **sdk-edges:** carry the SDK-&gt;producer type verdict onto each edge ([#531](https://github.com/carrick-tools/carrick/issues/531)) ([30c6e2d](https://github.com/carrick-tools/carrick/commit/30c6e2d62254af6f30dd5655e79c7747d904fd43))


### Bug Fixes

* **sidecar:** resolve route contracts declared in handler params and route schemas ([#533](https://github.com/carrick-tools/carrick/issues/533)) ([fffb722](https://github.com/carrick-tools/carrick/commit/fffb722c211d2b73f2f22fc754f30c565f871caa))

## [0.3.13](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.12...carrick-v0.3.13) (2026-08-22)


### Features

* **egress:** resolve factory, class-property and dynamic-import receivers ([#520](https://github.com/carrick-tools/carrick/issues/520)) ([d1622c0](https://github.com/carrick-tools/carrick/commit/d1622c0a723b249ba8b7e3fbb013ae9a4685207a))
* **sdk:** SDK-mediated consumer edges ([#524](https://github.com/carrick-tools/carrick/issues/524)) ([b57cc85](https://github.com/carrick-tools/carrick/commit/b57cc854a589e84529b13a89e62eae73a28edf1e))


### Bug Fixes

* **intents:** bound per-level concurrency and jitter the retry backoff ([#522](https://github.com/carrick-tools/carrick/issues/522)) ([6afe8f4](https://github.com/carrick-tools/carrick/commit/6afe8f4aeb8f2886fc774f1094df4830c3c946a8)), closes [#460](https://github.com/carrick-tools/carrick/issues/460)
* **scanner:** make every uploaded path repo-relative at one boundary ([#518](https://github.com/carrick-tools/carrick/issues/518)) ([9e19722](https://github.com/carrick-tools/carrick/commit/9e1972200fbd2f29f190c6c9de61dc76ba53f420))
* **scanner:** resolve mounted plugins by module, not by bare name ([#517](https://github.com/carrick-tools/carrick/issues/517)) ([6a101ca](https://github.com/carrick-tools/carrick/commit/6a101ca22f1274a1762558f59bb60f52eb1c1fd7))

## [0.3.12](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.11...carrick-v0.3.12) (2026-08-19)


### Features

* **scanner:** resolve external-call candidates through workspace wrappers ([#510](https://github.com/carrick-tools/carrick/issues/510)) ([#515](https://github.com/carrick-tools/carrick/issues/515)) ([10c1729](https://github.com/carrick-tools/carrick/commit/10c172960477426ddea744ca0d776c7a25e3b48e))

## [0.3.11](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.10...carrick-v0.3.11) (2026-08-19)


### Features

* **scanner:** deterministic SDK-mediated external call candidates ([#511](https://github.com/carrick-tools/carrick/issues/511)) ([ce2271b](https://github.com/carrick-tools/carrick/commit/ce2271bc979175dd894af6d1bc7fb0ac84643d3a)), closes [#510](https://github.com/carrick-tools/carrick/issues/510)
* **scanner:** retain egress domains, call lines, and env-var call sites ([#514](https://github.com/carrick-tools/carrick/issues/514)) ([0b10430](https://github.com/carrick-tools/carrick/commit/0b104308abfd955e0cc72d9451edd79f32e59853))

## [0.3.10](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.9...carrick-v0.3.10) (2026-08-10)


### Bug Fixes

* **eval:** make Tier-A scans hermetic + surface raw call targets in the projection ([#505](https://github.com/carrick-tools/carrick/issues/505)) ([#506](https://github.com/carrick-tools/carrick/issues/506)) ([a0268d0](https://github.com/carrick-tools/carrick/commit/a0268d0a8a3e7dee7fca560da61c8045b08f727e))
* normalize joined route paths so a slashless mount prefix cannot drop endpoints ([#509](https://github.com/carrick-tools/carrick/issues/509)) ([a71295e](https://github.com/carrick-tools/carrick/commit/a71295e182d3f07f70ebbdca003641f2e4b9f9e4))

## [0.3.9](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.8...carrick-v0.3.9) (2026-08-07)


### Bug Fixes

* **capture:** anchor subscriber payloads on the handler parameter ([#498](https://github.com/carrick-tools/carrick/issues/498)) ([#500](https://github.com/carrick-tools/carrick/issues/500)) ([c37fab5](https://github.com/carrick-tools/carrick/commit/c37fab59f30ce6c63619047f5afb9b875e6bb1d5))
* **sidecar:** recognise a referenced builder-chain descriptor ([#497](https://github.com/carrick-tools/carrick/issues/497)) ([#499](https://github.com/carrick-tools/carrick/issues/499)) ([113e477](https://github.com/carrick-tools/carrick/commit/113e4770488363a83d4096f09bac78bdcc32fe40))

## [0.3.8](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.7...carrick-v0.3.8) (2026-08-02)


### Bug Fixes

* **orchestrator:** drop wrapper-resolution echoes of an already-extracted call site ([#490](https://github.com/carrick-tools/carrick/issues/490)) ([d00e929](https://github.com/carrick-tools/carrick/commit/d00e929a02caaa1d9981e9b0ad1ee78582d94858))
* **type-compat:** stop guessing array-ness when the inference came back blind ([#491](https://github.com/carrick-tools/carrick/issues/491)) ([f24c701](https://github.com/carrick-tools/carrick/commit/f24c701b4c7a3482269f6ced1254dcb89a2e671f))


### Documentation

* **research:** cross-repo type-checking strategy (structural inlining vs real .d.ts emit) + ts-go revisit trigger ([#262](https://github.com/carrick-tools/carrick/issues/262)) ([a7684bc](https://github.com/carrick-tools/carrick/commit/a7684bcf019ba8538ea3b2d099876316ec1787b9))

## [0.3.7](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.6...carrick-v0.3.7) (2026-07-28)


### Features

* **cloud:** stage oversized CloudRepoData via presigned S3 ([#486](https://github.com/carrick-tools/carrick/issues/486)) ([#487](https://github.com/carrick-tools/carrick/issues/487)) ([71537fc](https://github.com/carrick-tools/carrick/commit/71537fc94a96de820ba92962d6d4a6bde8bf21da))

## [0.3.6](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.5...carrick-v0.3.6) (2026-07-28)


### Features

* **visitor:** index class methods as first-class functions ([#483](https://github.com/carrick-tools/carrick/issues/483)) ([#484](https://github.com/carrick-tools/carrick/issues/484)) ([281376e](https://github.com/carrick-tools/carrick/commit/281376eec9f86111723d372ad3f0db674ecae50b))

## [0.3.5](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.4...carrick-v0.3.5) (2026-07-27)


### Bug Fixes

* **engine:** bump CACHE_VERSION so 0.3.5 extraction changes reach unchanged files ([#480](https://github.com/carrick-tools/carrick/issues/480)) ([28ecc76](https://github.com/carrick-tools/carrick/commit/28ecc76d20ebd657492d1961ab0b38ca384df343))
* **routing:** select file-based conventions from declared dependencies ([#479](https://github.com/carrick-tools/carrick/issues/479)) ([eab4a6f](https://github.com/carrick-tools/carrick/commit/eab4a6f2defd73251ffa5b428f18f391e50e1ba7))

## [0.3.4](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.3...carrick-v0.3.4) (2026-07-27)


### Features

* **routing:** derive endpoints for flat file-based route modules ([#476](https://github.com/carrick-tools/carrick/issues/476)) ([c2d951f](https://github.com/carrick-tools/carrick/commit/c2d951fa322b2959555a748df2c40ab2a25b21ab)), closes [#473](https://github.com/carrick-tools/carrick/issues/473)


### Bug Fixes

* **scanner:** follow re-export barrels when resolving wrapper imports ([#475](https://github.com/carrick-tools/carrick/issues/475)) ([01312aa](https://github.com/carrick-tools/carrick/commit/01312aa2de5dc257b2f58d9c3338663461283917)), closes [#472](https://github.com/carrick-tools/carrick/issues/472)

## [0.3.3](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.2...carrick-v0.3.3) (2026-07-27)


### Features

* **scanner:** capture end_line for function definitions ([#459](https://github.com/carrick-tools/carrick/issues/459)) ([e7bbda5](https://github.com/carrick-tools/carrick/commit/e7bbda585f4241e6b82379d5a3d26596bd212ebd))


### Bug Fixes

* **cloud:** enable reqwest gzip so large-project reads inflate ([#471](https://github.com/carrick-tools/carrick/issues/471)) ([08c62b3](https://github.com/carrick-tools/carrick/commit/08c62b31170676935ae12f0811c03635a2cde7e0))
* fetch-depth: 0 for incremental Carrick scans (FAR-76) ([#453](https://github.com/carrick-tools/carrick/issues/453)) ([f5a11b7](https://github.com/carrick-tools/carrick/commit/f5a11b79e12b03a2b1b001537cd69691f0ad935b))
* **scanner:** distinguish force-analyzed drops from candidate-id misses ([#462](https://github.com/carrick-tools/carrick/issues/462)) ([733e0c1](https://github.com/carrick-tools/carrick/commit/733e0c112afe6026c2f5d5b69b7964dc1143da97))
* **scanner:** resolve NodeNext `.js` import specifiers to their TS source ([#469](https://github.com/carrick-tools/carrick/issues/469)) ([41b2e03](https://github.com/carrick-tools/carrick/commit/41b2e03568c49fe92c5c4e87f18bae4b6ed320dd)), closes [#468](https://github.com/carrick-tools/carrick/issues/468)
* **scanner:** strip a dependency-injected base from the consumer match key ([#467](https://github.com/carrick-tools/carrick/issues/467)) ([#470](https://github.com/carrick-tools/carrick/issues/470)) ([fb70d12](https://github.com/carrick-tools/carrick/commit/fb70d12c4fc366453a23b2d662671dca93aa485f))
* **verified:** emit honest per-endpoint type verdicts ([#455](https://github.com/carrick-tools/carrick/issues/455), [#456](https://github.com/carrick-tools/carrick/issues/456)) ([#457](https://github.com/carrick-tools/carrick/issues/457)) ([bccf74e](https://github.com/carrick-tools/carrick/commit/bccf74efafadaf087559644353f00158c7f4deed))


### Documentation

* fix stale "exported functions" index-scope claims ([#458](https://github.com/carrick-tools/carrick/issues/458)) ([092787d](https://github.com/carrick-tools/carrick/commit/092787da2a817a77246c686d10f29110dd0d7900))

## [0.3.2](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.1...carrick-v0.3.2) (2026-07-22)


### Bug Fixes

* **type-compat:** verify Unknown-state sides with a resolved v2 surface ([#448](https://github.com/carrick-tools/carrick/issues/448)) ([f0fdffa](https://github.com/carrick-tools/carrick/commit/f0fdffa3ad8e0591e9e88e21d714e55ae56c776f))

## [0.3.1](https://github.com/carrick-tools/carrick/compare/carrick-v0.3.0...carrick-v0.3.1) (2026-07-21)


### Features

* **sidecar:** parse yarn-berry and bun text lockfiles for bare-checkout pins ([#434](https://github.com/carrick-tools/carrick/issues/434)) ([4045606](https://github.com/carrick-tools/carrick/commit/40456065067f815665aacae885217748464305ac)), closes [#430](https://github.com/carrick-tools/carrick/issues/430)


### Bug Fixes

* **evals:** fold carrick.json service names to corpus repo dirs in the edge join ([#431](https://github.com/carrick-tools/carrick/issues/431)) ([#435](https://github.com/carrick-tools/carrick/issues/435)) ([bc2ecbf](https://github.com/carrick-tools/carrick/commit/bc2ecbf223e04997fe253e22aed7b70e59bfe801))
* **scanner:** resolve `./types.js` imports to the `.ts` sibling ([#148](https://github.com/carrick-tools/carrick/issues/148)) ([#443](https://github.com/carrick-tools/carrick/issues/443)) ([007241b](https://github.com/carrick-tools/carrick/commit/007241b6e6830ff93d2ac6fa8baacad03a16405d))
* **sidecar:** abstain on wrapped response-envelope machinery ([#371](https://github.com/carrick-tools/carrick/issues/371)) ([#445](https://github.com/carrick-tools/carrick/issues/445)) ([53274af](https://github.com/carrick-tools/carrick/commit/53274af4720d4cd9f0b72d0d019c9ef09b6e6564))
* **sidecar:** contain stub poison + fix value-only and builder-chain anchors ([#438](https://github.com/carrick-tools/carrick/issues/438), [#439](https://github.com/carrick-tools/carrick/issues/439)) ([#442](https://github.com/carrick-tools/carrick/issues/442)) ([7271698](https://github.com/carrick-tools/carrick/commit/7271698117b490f1a496f79df8b26aef17c47b7d))
* **sidecar:** recover inline literal response types under an unresolvable generic ([#433](https://github.com/carrick-tools/carrick/issues/433)) ([#437](https://github.com/carrick-tools/carrick/issues/437)) ([5678a54](https://github.com/carrick-tools/carrick/commit/5678a540c66799d9e022b2c642e5523baa145661))

## [0.3.0](https://github.com/carrick-tools/carrick/compare/carrick-v0.2.9...carrick-v0.3.0) (2026-07-20)


### ⚠ BREAKING CHANGES

* type-compat v2 — tsc as serializer and judge, ts_check deleted (the flip) ([#429](https://github.com/carrick-tools/carrick/issues/429))

### Features

* **evals:** install_corpus_deps dispatch input for bare-checkout eval arms ([#424](https://github.com/carrick-tools/carrick/issues/424)) ([3fd771d](https://github.com/carrick-tools/carrick/commit/3fd771d42e5f9c6ad3ec9b6ab05889b6f7654257))
* type-compat v2 — tsc as serializer and judge, ts_check deleted (the flip) ([#429](https://github.com/carrick-tools/carrick/issues/429)) ([5c889d2](https://github.com/carrick-tools/carrick/commit/5c889d260735d868ac5cf427e185c26bd49c53f0))

## [0.2.9](https://github.com/carrick-tools/carrick/compare/carrick-v0.2.8...carrick-v0.2.9) (2026-07-20)


### Features

* fail fast on Deno-native projects + inclusive requirements copy ([#366](https://github.com/carrick-tools/carrick/issues/366)) ([cc5e4b4](https://github.com/carrick-tools/carrick/commit/cc5e4b4542f11b912bb9e617431ab062935ddf19))
* pub/sub payload type capture via expression locators ([#386](https://github.com/carrick-tools/carrick/issues/386)) ([5e767d4](https://github.com/carrick-tools/carrick/commit/5e767d4658b2587a5312e8414aeb7089a9ef4940))
* **scanner:** deterministic subscriber anchors for object-literal, constructor, and two-arg subscribe shapes ([#409](https://github.com/carrick-tools/carrick/issues/409)) ([d78deaa](https://github.com/carrick-tools/carrick/commit/d78deaa239e5dbe638b1658d32fe238a3d54fd38))
* **scanner:** two-anchor arbitration for pub/sub payload anchors (witnessed borrow demotion) ([#414](https://github.com/carrick-tools/carrick/issues/414)) ([69cc7dd](https://github.com/carrick-tools/carrick/commit/69cc7dd0e50d8d98809808042e040b75b0298543))
* surface web-platform postMessage channel as pub/sub candidates ([#372](https://github.com/carrick-tools/carrick/issues/372)) ([75f5619](https://github.com/carrick-tools/carrick/commit/75f5619b800e657cc8010c6d78b37fb831adcae7))
* tag endpoint evidence with provenance (route vs mock/test handler) ([#384](https://github.com/carrick-tools/carrick/issues/384)) ([41b1b55](https://github.com/carrick-tools/carrick/commit/41b1b550281159b65ffb3d7a3df861588e3c6201))


### Bug Fixes

* **analyzer:** drop HTTP producer==consumer self-pair edges ([#410](https://github.com/carrick-tools/carrick/issues/410)) ([1fbbaa7](https://github.com/carrick-tools/carrick/commit/1fbbaa7adc39d99e1eb53bd1a81508614e36f861))
* apply symbol validation parity to pub/sub operations ([#406](https://github.com/carrick-tools/carrick/issues/406)) ([69d74b8](https://github.com/carrick-tools/carrick/commit/69d74b868ab7e2451d9130dd4f5521320cea33a1))
* backfill payload-less pub/sub ops from deterministic AST anchors ([#389](https://github.com/carrick-tools/carrick/issues/389)) ([26e4945](https://github.com/carrick-tools/carrick/commit/26e49451cf12142bd6e9d0ff9dc253d9752f5188))
* carry the member property on URL-scheme and awaited-call candidates ([#398](https://github.com/carrick-tools/carrick/issues/398)) ([23ac705](https://github.com/carrick-tools/carrick/commit/23ac705c071f77216642d3131dfe7225a23377e2))
* classify call-site-only match pairs as shared external contracts ([#385](https://github.com/carrick-tools/carrick/issues/385)) ([f29e095](https://github.com/carrick-tools/carrick/commit/f29e095ec6170880a541d5e9df3d7a254d051639))
* collapse inline env-var fallbacks in data-call targets ([#401](https://github.com/carrick-tools/carrick/issues/401)) ([75f8eee](https://github.com/carrick-tools/carrick/commit/75f8eee2c8dd7af5ba3794d2147d77be4aceeb8a))
* degrade gracefully when a type-check dependency is unresolvable ([#391](https://github.com/carrick-tools/carrick/issues/391)) ([99cb2ab](https://github.com/carrick-tools/carrick/commit/99cb2abf3ee7117b4540c5e0734285d185998bb8)), closes [#390](https://github.com/carrick-tools/carrick/issues/390)
* drop LLM pub/sub ops whose topic has no literal witness in the file ([#395](https://github.com/carrick-tools/carrick/issues/395)) ([2283bb2](https://github.com/carrick-tools/carrick/commit/2283bb22e25f2f6e78c7a8afcc9b65e774d0662e))
* fall back to backing type when graphql resolver_line is unusable ([#404](https://github.com/carrick-tools/carrick/issues/404)) ([5095d3f](https://github.com/carrick-tools/carrick/commit/5095d3fb22592da6956677bab40f1b3914ac7af9))
* fan mount-alias prefixes out into one endpoint per alias ([#393](https://github.com/carrick-tools/carrick/issues/393)) ([b740898](https://github.com/carrick-tools/carrick/commit/b7408983ab71e9bec6242a6972b2bb8d4421111c)), closes [#373](https://github.com/carrick-tools/carrick/issues/373)
* hash repo-relative call-site paths so scanner output is machine-independent ([#394](https://github.com/carrick-tools/carrick/issues/394)) ([8701fa1](https://github.com/carrick-tools/carrick/commit/8701fa1757406a0a7805296c8b30d7fc8777877d)), closes [#355](https://github.com/carrick-tools/carrick/issues/355)
* match ignore patterns against path segments, not substrings ([#382](https://github.com/carrick-tools/carrick/issues/382)) ([64cdf17](https://github.com/carrick-tools/carrick/commit/64cdf171bd956e2ebe1d2ea3be9a713a125e3944))
* **match:** gate cross-repo pairing on literal path agreement ([#383](https://github.com/carrick-tools/carrick/issues/383)) ([4443280](https://github.com/carrick-tools/carrick/commit/4443280dbb4fb382148ffd07bbb1587297c35868))
* name both sides of cross-repo match rows by the service-qualified id ([#396](https://github.com/carrick-tools/carrick/issues/396)) ([9ac5202](https://github.com/carrick-tools/carrick/commit/9ac52023000545f89dce2860acd01209b43ec8cf)), closes [#368](https://github.com/carrick-tools/carrick/issues/368)
* resolve env-var aliases through imported config-object properties ([#388](https://github.com/carrick-tools/carrick/issues/388)) ([319b497](https://github.com/carrick-tools/carrick/commit/319b497970046fc9611227f8756c00b130bec776))
* **scanner:** count all six response sections in result_score ([#412](https://github.com/carrick-tools/carrick/issues/412)) ([b5a8c73](https://github.com/carrick-tools/carrick/commit/b5a8c730439b2a198d739591974f411e1db7755a))


### Documentation

* add estimation conventions in agent execution time to AGENTS.md ([#408](https://github.com/carrick-tools/carrick/issues/408)) ([7c5c002](https://github.com/carrick-tools/carrick/commit/7c5c002a4dca8bc4e25983877ec8c0d887835f11))
* document crates/carrick-match and its wasm release artifact ([#331](https://github.com/carrick-tools/carrick/issues/331)) ([ccb057d](https://github.com/carrick-tools/carrick/commit/ccb057d0f887dd09e697b6fc88eb3fd25b19707f))
* restructure docs/ into reference/archive with a map and eval runbook ([#392](https://github.com/carrick-tools/carrick/issues/392)) ([2b42b93](https://github.com/carrick-tools/carrick/commit/2b42b9314ca99a9399770954f5cdb2aa7583dca0))
* type-compat v2 design — compiler-native artifacts in a synthetic monorepo ([#299](https://github.com/carrick-tools/carrick/issues/299)) ([2e09a25](https://github.com/carrick-tools/carrick/commit/2e09a25c69ae549a04c0a2bfc1590a55cfc68b40))
* user-scoped MCP install; refresh agent guidance to the workflow loop ([#375](https://github.com/carrick-tools/carrick/issues/375)) ([5f71f68](https://github.com/carrick-tools/carrick/commit/5f71f685a0d11825c93888913ba16d435714b2fe))

## [0.2.8](https://github.com/daveymoores/carrick/compare/carrick-v0.2.7...carrick-v0.2.8) (2026-07-12)


### Features

* persist per-pair ts_check verdicts into CloudRepoData ([#351](https://github.com/daveymoores/carrick/issues/351) part 1) ([#362](https://github.com/daveymoores/carrick/issues/362)) ([55904e5](https://github.com/daveymoores/carrick/commit/55904e5e5d4e13a3c74a83567e07d7ddede65500))


### Bug Fixes

* **extraction:** deterministic guards for request-type borrow + graphql-over-http target ([#361](https://github.com/daveymoores/carrick/issues/361)) ([#363](https://github.com/daveymoores/carrick/issues/363)) ([2ed6762](https://github.com/daveymoores/carrick/commit/2ed6762967180887b1f1a148e8d1c2044bb3bc00))

## [0.2.7](https://github.com/daveymoores/carrick/compare/carrick-v0.2.6...carrick-v0.2.7) (2026-07-12)


### Bug Fixes

* canonicalize literal-origin consumer call keys + suppress self-calls ([#354](https://github.com/daveymoores/carrick/issues/354)) ([47b1d45](https://github.com/daveymoores/carrick/commit/47b1d450ce55da6cb3b17d659630e8775992509e))
* **corpus-1:** label audit-webhook call + add resolveOrders resolver ([#358](https://github.com/daveymoores/carrick/issues/358)) ([418f106](https://github.com/daveymoores/carrick/commit/418f1061de39cb8749af90c3ae38bd59b1e0089e))
* **extraction:** normalize spurious .ts on type_import_source deterministically (flake pattern 1) ([#360](https://github.com/daveymoores/carrick/issues/360)) ([b68fc85](https://github.com/daveymoores/carrick/commit/b68fc851c9e3f591f00e6f04957f846cafec80b2))
* suppress intra-repo pub/sub self-loops in cross-repo projection ([#353](https://github.com/daveymoores/carrick/issues/353)) ([47cb1c1](https://github.com/daveymoores/carrick/commit/47cb1c1077309bfbf889e8926b4c4370f3ccea0f))

## [0.2.6](https://github.com/daveymoores/carrick/compare/carrick-v0.2.5...carrick-v0.2.6) (2026-07-11)


### Bug Fixes

* **sidecar:** anchor call_result from the explicit call generic when the client type is untyped ([#348](https://github.com/daveymoores/carrick/issues/348)) ([2831d6f](https://github.com/daveymoores/carrick/commit/2831d6fdb27e679e382c7053aa90e2cd984d50a4))

## [0.2.5](https://github.com/daveymoores/carrick/compare/carrick-v0.2.4...carrick-v0.2.5) (2026-07-11)


### Bug Fixes

* **sidecar:** tolerate SWC 1-based spans when binding a call_result locator ([#346](https://github.com/daveymoores/carrick/issues/346)) ([c8b74e4](https://github.com/daveymoores/carrick/commit/c8b74e4c9bc620aabb0aaab41a1814b113bd22b8))

## [0.2.4](https://github.com/daveymoores/carrick/compare/carrick-v0.2.3...carrick-v0.2.4) (2026-07-11)


### Bug Fixes

* **sidecar:** recover the consumer array depth for multi-line call sites ([#344](https://github.com/daveymoores/carrick/issues/344)) ([041e084](https://github.com/daveymoores/carrick/commit/041e08495f5fe9616f5f1730817257f790f2532c))

## [0.2.3](https://github.com/daveymoores/carrick/compare/carrick-v0.2.2...carrick-v0.2.3) (2026-07-11)


### Bug Fixes

* **comment:** polish contract-risk rows: runner paths, stray quote, declared param names ([#340](https://github.com/daveymoores/carrick/issues/340)) ([c844fc9](https://github.com/daveymoores/carrick/commit/c844fc9f9d27fb989b1095ec6cea08ab56c5e15f))
* **engine:** drop duplicate same-key producer manifest entries and dedup identical findings rows ([#342](https://github.com/daveymoores/carrick/issues/342)) ([d763245](https://github.com/daveymoores/carrick/commit/d7632457c5d7f3942c0e5949e2ed1d1eddcafb3b))
* **extraction:** sanitize LLM-emitted route paths and re-anchor them to the registration literal ([#343](https://github.com/daveymoores/carrick/issues/343)) ([1033890](https://github.com/daveymoores/carrick/commit/10338907f1d45949134ccd6ae7a9ccf2ff182804)), closes [#332](https://github.com/daveymoores/carrick/issues/332)
* **matching:** a param segment never matches an empty or whitespace segment ([#338](https://github.com/daveymoores/carrick/issues/338)) ([3e012be](https://github.com/daveymoores/carrick/commit/3e012bec0ad807c3ec41fc9290fe0acf0215c20b)), closes [#333](https://github.com/daveymoores/carrick/issues/333)
* **sidecar:** report element anchor + array_depth on call_result inference ([#341](https://github.com/daveymoores/carrick/issues/341)) ([fb6e8bb](https://github.com/daveymoores/carrick/commit/fb6e8bb62349987774953023240036843a666211))
* **sidecar:** trailing comma no longer defeats matchByText, reverse match needs 50% coverage ([#339](https://github.com/daveymoores/carrick/issues/339)) ([fd999e1](https://github.com/daveymoores/carrick/commit/fd999e191a94135866de8c4dbb3a98027ea4258f)), closes [#335](https://github.com/daveymoores/carrick/issues/335)


### CI/CD

* build carrick-match wasm artifact on release and dispatch pin bump to carrick-cloud ([#329](https://github.com/daveymoores/carrick/issues/329)) ([5975ebf](https://github.com/daveymoores/carrick/commit/5975ebf65b9a42746479fccd623ff664e496e025))

## [0.2.2](https://github.com/daveymoores/carrick/compare/carrick-v0.2.1...carrick-v0.2.2) (2026-07-10)


### Refactoring

* **matching:** extract carrick-match crate (paths_match + is_param_segment) with wasm feature ([#327](https://github.com/daveymoores/carrick/issues/327)) ([ecdbcfc](https://github.com/daveymoores/carrick/commit/ecdbcfc8d43ffc6d1db3a2b0dd315a55849ca6b5))

## [0.2.1](https://github.com/daveymoores/carrick/compare/carrick-v0.2.0...carrick-v0.2.1) (2026-07-10)


### Bug Fixes

* **action:** launch polish — fail loudly on missing id-token permission, stream scan output live ([#322](https://github.com/daveymoores/carrick/issues/322)) ([3fbfe6c](https://github.com/daveymoores/carrick/commit/3fbfe6cceee7794e3ec6de368a75b5aa3976f119))

## [0.2.0](https://github.com/daveymoores/carrick/compare/carrick-v0.1.40...carrick-v0.2.0) (2026-07-09)


### ⚠ BREAKING CHANGES

* **findings:** post-pr-comment relay removed; PR surfaces require the post-pr-result cloud pipeline.

### Features

* **compat:** type-check cross-repo SOCKET edges end-to-end ([#273](https://github.com/daveymoores/carrick/issues/273)) ([153d19b](https://github.com/daveymoores/carrick/commit/153d19b2976f771770bfdec8c5e87617c6b8c4ad))
* **eval:** add cross-repo metric fields to EvalRunRecord (S6 record-half) ([#212](https://github.com/daveymoores/carrick/issues/212)) ([0635707](https://github.com/daveymoores/carrick/commit/0635707fe359b282d1036364bd645fedf32ed219))
* **eval:** archive ts_check output + de-collapse projection by (key, role) ([#261](https://github.com/daveymoores/carrick/issues/261)) ([1e72fb7](https://github.com/daveymoores/carrick/commit/1e72fb76a7b626fe3b6d83d1fc93da125693c71b)), closes [#207](https://github.com/daveymoores/carrick/issues/207)
* **eval:** eval-oss workflow — remote corpus at pinned SHAs, dispatch-time labels ([#316](https://github.com/daveymoores/carrick/issues/316)) ([5367999](https://github.com/daveymoores/carrick/commit/5367999d4427e092fa92fae596cc263212f234f1))
* **eval:** full S4 cross-repo scorer — types/compat/deps/negatives/owner + GraphQL/socket ([#223](https://github.com/daveymoores/carrick/issues/223)) ([#225](https://github.com/daveymoores/carrick/issues/225)) ([b3ef66f](https://github.com/daveymoores/carrick/commit/b3ef66f5f5f969e965c3314a3893d32e89446485))
* **eval:** live cross-repo scorer — endpoint-set + match F1 (S4 thin slice) ([#215](https://github.com/daveymoores/carrick/issues/215)) ([cc868e1](https://github.com/daveymoores/carrick/commit/cc868e19258e0c33e9564c097a55ea59b21edda8))
* **eval:** LocalDirStorage + offline two-phase cross-repo harness (S2) ([#211](https://github.com/daveymoores/carrick/issues/211)) ([4def505](https://github.com/daveymoores/carrick/commit/4def50506c62c03aa38669da7c9f2a1008327991))
* **eval:** surface cross_repo_matches + type manifest + deps in EvalProjection (S1) ([#209](https://github.com/daveymoores/carrick/issues/209)) ([9f08ee6](https://github.com/daveymoores/carrick/commit/9f08ee6a56ae1366e6f04dba240c1c1c6a44f1f5))
* **eval:** xrepo-corpus-3 — messy-realism cross-repo corpus + kind-aware decoy scoring ([#303](https://github.com/daveymoores/carrick/issues/303)) ([5abd14e](https://github.com/daveymoores/carrick/commit/5abd14e00f6dd17afea6c7c9c8b36a5843a52621))
* **extraction:** pub/sub candidates are an exhaustive checklist for the analyzer ([#320](https://github.com/daveymoores/carrick/issues/320)) ([bf9d355](https://github.com/daveymoores/carrick/commit/bf9d355c2be974d5046b6f1327dc82df2b2f1ae4))
* **extraction:** route GraphQL/socket ops into the type pipeline ([#245](https://github.com/daveymoores/carrick/issues/245) Phase 1) ([#251](https://github.com/daveymoores/carrick/issues/251)) ([8253eaa](https://github.com/daveymoores/carrick/commit/8253eaa619f3d0f62f1dc0b3b51096aa1e1c0dc0))
* **findings:** typed findings + post-pr-result structured wire payload ([#313](https://github.com/daveymoores/carrick/issues/313)) ([a8a6e7e](https://github.com/daveymoores/carrick/commit/a8a6e7e7bf5cb04a6b8237d7444daf807b03db12))
* **graphql:** cross-repo compat checking (edge query|order → compatible) ([#278](https://github.com/daveymoores/carrick/issues/278)) ([39d1d61](https://github.com/daveymoores/carrick/commit/39d1d61637bcb6c5dda8e2a6bfa9e5c6a3c03c83))
* **graphql:** locate co-located consumer result types via file-analyzer hints ([#268](https://github.com/daveymoores/carrick/issues/268)) ([#298](https://github.com/daveymoores/carrick/issues/298)) ([107f41f](https://github.com/daveymoores/carrick/commit/107f41f9b313a9ed8509dde3060f17916b001055))
* **graphql:** resolve consumer bound type from client.request&lt;T&gt; call site ([#275](https://github.com/daveymoores/carrick/issues/275)) ([84d6d3d](https://github.com/daveymoores/carrick/commit/84d6d3dde6a3714321f3d1f153557bb12a82ffe9))
* **graphql:** resolve producer types from resolver functions (scanner-only) ([#276](https://github.com/daveymoores/carrick/issues/276)) ([3aa881e](https://github.com/daveymoores/carrick/commit/3aa881e729559d01033ea4532588c6694c21a222))
* **graphql:** resolve resolver-less SDL producers via co-located backing type ([#248](https://github.com/daveymoores/carrick/issues/248)) ([#296](https://github.com/daveymoores/carrick/issues/296)) ([6d91033](https://github.com/daveymoores/carrick/commit/6d910331898e3a18773b4cbe0b03d2d304cdfba3))
* **intents:** CARRICK_SKIP_INTENTS flag skips /generate-intent lambda calls ([#314](https://github.com/daveymoores/carrick/issues/314)) ([b829576](https://github.com/daveymoores/carrick/commit/b829576306699eaa27b36aec836df95e97dbc258))
* **intents:** repo-relative cloud paths, full-scan intent reuse, trivial-body gate ([#312](https://github.com/daveymoores/carrick/issues/312)) ([d8d8f1c](https://github.com/daveymoores/carrick/commit/d8d8f1c90db7300a40d3cf8f80532fa25c27ba32))
* pub/sub family protocol + xrepo-corpus-2 (event-driven accuracy corpus) ([#288](https://github.com/daveymoores/carrick/issues/288)) ([5c35fba](https://github.com/daveymoores/carrick/commit/5c35fba369b579c4000a6d0fc22904b1ddc2d1fd))
* **pubsub:** gated candidate-surfacing for pub/sub call sites ([#289](https://github.com/daveymoores/carrick/issues/289)) ([d2a8d2b](https://github.com/daveymoores/carrick/commit/d2a8d2b69cd5fcf55134d1cae9871a4cee8082d5))
* **scanner:** two-tier Signal 7 gate — shape-gate injected/inherited messaging clients ([#317](https://github.com/daveymoores/carrick/issues/317)) ([#319](https://github.com/daveymoores/carrick/issues/319)) ([77bcc7e](https://github.com/daveymoores/carrick/commit/77bcc7e1c1dd948cd09103717cdadccaa825271b))
* **schema:** trace-rule primary_type_symbol descriptions (anchor accuracy) ([#258](https://github.com/daveymoores/carrick/issues/258)) ([9629ed8](https://github.com/daveymoores/carrick/commit/9629ed8256a7928133637e6ee4ed670606903c43))


### Bug Fixes

* **compat:** key type-compat verdicts per consumer, not per producer ([#260](https://github.com/daveymoores/carrick/issues/260)) ([#264](https://github.com/daveymoores/carrick/issues/264)) ([9f3ed50](https://github.com/daveymoores/carrick/commit/9f3ed50dba4c5cfac8fec7fb5e32fb9fbef0e0aa))
* **compat:** normalize path params in the verdict-join so ts_check verdicts reach the score ([#271](https://github.com/daveymoores/carrick/issues/271)) ([a1d071e](https://github.com/daveymoores/carrick/commit/a1d071ecc311f10d1f41def337cab33594243157))
* **engine:** exclude workspace-internal packages from the synthetic type-check npm install ([#308](https://github.com/daveymoores/carrick/issues/308)) ([f251fe6](https://github.com/daveymoores/carrick/commit/f251fe6b3ff3b914d340e25556877c81ad0a24df))
* **engine:** harden synthetic type-check install — no lifecycle scripts, no non-registry version protocols ([#318](https://github.com/daveymoores/carrick/issues/318)) ([6ae0fde](https://github.com/daveymoores/carrick/commit/6ae0fdeb9a149ee6cebe25b9397ab70927aa01f5))
* **engine:** per-service cross-repo .d.ts bundles so monorepo producer types survive ([#270](https://github.com/daveymoores/carrick/issues/270)) ([195be31](https://github.com/daveymoores/carrick/commit/195be3109774283f166000c5673a5c249a6a6345))
* **engine:** scope git invocations to repo_path (ignore ambient GIT_DIR) ([#210](https://github.com/daveymoores/carrick/issues/210)) ([32f20ea](https://github.com/daveymoores/carrick/commit/32f20ea7bc02778cc8c14c4909639fa3cb1c75f3))
* **eval:** GraphQL/socket cross-repo edges + real type-anchor & resolution metrics ([#232](https://github.com/daveymoores/carrick/issues/232), [#233](https://github.com/daveymoores/carrick/issues/233)) ([#239](https://github.com/daveymoores/carrick/issues/239)) ([b4376f5](https://github.com/daveymoores/carrick/commit/b4376f5c89de9d923d3a73229e1e3e043543601c))
* **eval:** produce cross-repo compat verdicts in the offline harness + non-blocking §7 guard ([#226](https://github.com/daveymoores/carrick/issues/226)) ([#231](https://github.com/daveymoores/carrick/issues/231)) ([729d9ed](https://github.com/daveymoores/carrick/commit/729d9edbf7d6f7f8db1c24ab8d209d8456f7d090))
* **eval:** projection type-slot correctness + sidecar request-body locator convergence ([#297](https://github.com/daveymoores/carrick/issues/297)) ([a7ebb41](https://github.com/daveymoores/carrick/commit/a7ebb41e9a37fb7809f000fc16839cdb8f3eeb5a))
* **eval:** resolve spurious GraphQL 'orders' query ([#228](https://github.com/daveymoores/carrick/issues/228)) ([#229](https://github.com/daveymoores/carrick/issues/229)) ([d654417](https://github.com/daveymoores/carrick/commit/d65441743cfd9149be1ebdfc918e1a423e63dfdb))
* **extraction:** deterministically extract route-descriptor endpoints ([#234](https://github.com/daveymoores/carrick/issues/234)) ([#237](https://github.com/daveymoores/carrick/issues/237)) ([84a74a8](https://github.com/daveymoores/carrick/commit/84a74a8e5fc1d9ad295ff925ed1bd08a0220e261))
* **extraction:** extract raw-handler GET /gateway/health producer ([#227](https://github.com/daveymoores/carrick/issues/227)) ([#230](https://github.com/daveymoores/carrick/issues/230)) ([56e0453](https://github.com/daveymoores/carrick/commit/56e0453ff80dc001caa8b9640d3a320345f069f5))
* **extraction:** force pubsub + data-call locator emission via schema required-ness (lever D) ([#300](https://github.com/daveymoores/carrick/issues/300)) ([e43c06d](https://github.com/daveymoores/carrick/commit/e43c06dfc73987ba713acbf176fba47aebb85926))
* **extraction:** resolve env-var base URLs aliased through a local const ([#218](https://github.com/daveymoores/carrick/issues/218)) ([#219](https://github.com/daveymoores/carrick/issues/219)) ([b47e408](https://github.com/daveymoores/carrick/commit/b47e4081ea52fd14e7376a694ab2bd42fda37352))
* **extraction:** suppress non-matchable call noise (templated wrapper paths + graphql transport POSTs) ([#310](https://github.com/daveymoores/carrick/issues/310)) ([d981cb4](https://github.com/daveymoores/carrick/commit/d981cb4cca0f076e2280af9791fa4515e8cbe52d))
* **file_finder:** exclude storybook stories and .storybook config from scans ([#315](https://github.com/daveymoores/carrick/issues/315)) ([3c94ffc](https://github.com/daveymoores/carrick/commit/3c94ffc30b1177145c533a3ecf3811afc0f66e32))
* **graphql:** deterministic SDL type anchor for producers ([#248](https://github.com/daveymoores/carrick/issues/248)) ([#269](https://github.com/daveymoores/carrick/issues/269)) ([d6c196b](https://github.com/daveymoores/carrick/commit/d6c196b4cfebe7343469ffa000e25066e878fced))
* **graphql:** scope SDL discovery to the service's own roots ([#242](https://github.com/daveymoores/carrick/issues/242)) ([#252](https://github.com/daveymoores/carrick/issues/252)) ([ab8292b](https://github.com/daveymoores/carrick/commit/ab8292ba8dbe35d93920acc47bff7adab4267767))
* **hooks:** isolate git env in pre-commit + block on test failure ([#216](https://github.com/daveymoores/carrick/issues/216)) ([692ed97](https://github.com/daveymoores/carrick/commit/692ed9776106cf0758cbade22b025201901f9966))
* keep ts_check manifests HTTP-only so compat verdicts survive non-HTTP entries ([#254](https://github.com/daveymoores/carrick/issues/254)) ([99d57f7](https://github.com/daveymoores/carrick/commit/99d57f73a673230f821aa2313e117644ac071223))
* **orchestrator:** resolve bare import specifiers through tsconfig paths mappings ([#305](https://github.com/daveymoores/carrick/issues/305)) ([11a7374](https://github.com/daveymoores/carrick/commit/11a73747a4dcf96b6137fab4f7445c66413f69dc))
* **pubsub:** disambiguate fan-in publisher aliases by call site ([#290](https://github.com/daveymoores/carrick/issues/290)) ([57896e7](https://github.com/daveymoores/carrick/commit/57896e7f304a3673bedb452239b7b15ea872a27d))
* **scanner:** gate deterministic route descriptors to real registries ([#241](https://github.com/daveymoores/carrick/issues/241)) ([#249](https://github.com/daveymoores/carrick/issues/249)) ([dcf51d1](https://github.com/daveymoores/carrick/commit/dcf51d19e7f1df0c196a5c06a976831b2e2524ed)), closes [#207](https://github.com/daveymoores/carrick/issues/207)
* **schema:** require endpoint payload locators; scope type-slot to response ([#274](https://github.com/daveymoores/carrick/issues/274)) ([df4594d](https://github.com/daveymoores/carrick/commit/df4594dabd7cdeb5bbebdd0a9c51d647c4ba8c30))
* semver-incompatible dep conflicts + drop synthetic anchor fallback (eval 85%→91%) ([#279](https://github.com/daveymoores/carrick/issues/279)) ([f20dd41](https://github.com/daveymoores/carrick/commit/f20dd410993b17592eb24a728cf3e20bed8a4e07))
* **sidecar:** drill through JSON.stringify(arg) for request-body inference ([#267](https://github.com/daveymoores/carrick/issues/267)) ([552a07b](https://github.com/daveymoores/carrick/commit/552a07b795d86dba5f94e5d5deb807aa922d307e))
* **sidecar:** expand inferred consumer types structurally ([#257](https://github.com/daveymoores/carrick/issues/257)) ([#259](https://github.com/daveymoores/carrick/issues/259)) ([88f83af](https://github.com/daveymoores/carrick/commit/88f83af05e566485c37e2d522b2531f9ec04284f))
* **sidecar:** expand resolved request-body type structurally ([#272](https://github.com/daveymoores/carrick/issues/272)) ([331e8c2](https://github.com/daveymoores/carrick/commit/331e8c296ab178caae06d03fa9318616cd4dd8ff))
* **sidecar:** follow route-registration into handler for type inference (incl. line-only anchors) ([#295](https://github.com/daveymoores/carrick/issues/295)) ([12e1464](https://github.com/daveymoores/carrick/commit/12e1464b21b085af929780f23e74fb31602d0cb9))
* **sidecar:** inline named member types in expanded_definition ([#246](https://github.com/daveymoores/carrick/issues/246)) ([#255](https://github.com/daveymoores/carrick/issues/255)) ([4216a2e](https://github.com/daveymoores/carrick/commit/4216a2eef03bd77bd9f756cde6e7740da854113e))
* **sidecar:** producer structural expansion + deterministic type anchor ([#265](https://github.com/daveymoores/carrick/issues/265)) ([61ae9bc](https://github.com/daveymoores/carrick/commit/61ae9bcbe75bcf5aec4bfaf44e0d2acc8adb512f))
* **ts_check:** abstain instead of false-compatible on dangling library types (MVP safety) ([#302](https://github.com/daveymoores/carrick/issues/302)) ([79059d1](https://github.com/daveymoores/carrick/commit/79059d17641a057ac5cd4861bb16f76ae6f173cb))
* **ts_check:** correct HTTP request-body assignability direction (+ eval pins) ([#301](https://github.com/daveymoores/carrick/issues/301)) ([553f0a4](https://github.com/daveymoores/carrick/commit/553f0a491a350a1d62f5b07e21b03e68a4212e7c))
* **ts_check:** tag injected `= unknown` placeholder so genuine unknown isn't downgraded ([#244](https://github.com/daveymoores/carrick/issues/244)) ([#250](https://github.com/daveymoores/carrick/issues/250)) ([925fd0c](https://github.com/daveymoores/carrick/commit/925fd0c294fa835871aa3a7dc035e0309267f7dd)), closes [#207](https://github.com/daveymoores/carrick/issues/207)
* **ts_check:** treat unknown as unverifiable + land consumer type shape in bundle ([#235](https://github.com/daveymoores/carrick/issues/235)) ([#238](https://github.com/daveymoores/carrick/issues/238)) ([6361d7f](https://github.com/daveymoores/carrick/commit/6361d7f3a351afd2c29f9232f68099002025f326)), closes [#207](https://github.com/daveymoores/carrick/issues/207)
* **types:** keep use-site array-ness on explicit anchor bundles ([#309](https://github.com/daveymoores/carrick/issues/309)) ([20386e2](https://github.com/daveymoores/carrick/commit/20386e2bbd7a0d8df1b8d0cc9c129b6c87dc0815))


### Refactoring

* single canonical consumer-call key (kill conflicting normalization paths) ([#294](https://github.com/daveymoores/carrick/issues/294)) ([954485c](https://github.com/daveymoores/carrick/commit/954485cbadaf4649026c68bcbac8d8ef1058e31f))


### CI/CD

* **eval:** push Tier-A records to cloud eval history ([#198](https://github.com/daveymoores/carrick/issues/198)) ([479785b](https://github.com/daveymoores/carrick/commit/479785bb1914853b93b90ada0de6f6d39b1dbae2))
* run the ts_check test suite in CI ([#280](https://github.com/daveymoores/carrick/issues/280)) ([3045a68](https://github.com/daveymoores/carrick/commit/3045a6869315e00c553e4545168bb26aa6fee8c3))

## [0.1.40](https://github.com/daveymoores/carrick/compare/carrick-v0.1.39...carrick-v0.1.40) (2026-06-24)


### Bug Fixes

* **analyzer:** canonical endpoint/call ordering + cassette hard gate ([#195](https://github.com/daveymoores/carrick/issues/195)) ([49f94cf](https://github.com/daveymoores/carrick/commit/49f94cf7f442685769b6143d71c7d0d2759f137f))

## [0.1.39](https://github.com/daveymoores/carrick/compare/carrick-v0.1.38...carrick-v0.1.39) (2026-06-23)


### Performance

* **file-analyzer:** front-load stable guidance for implicit prompt caching ([#193](https://github.com/daveymoores/carrick/issues/193)) ([c30dc08](https://github.com/daveymoores/carrick/commit/c30dc08d8bf80e0807f4e01aa3d058e6db92af9b))

## [0.1.38](https://github.com/daveymoores/carrick/compare/carrick-v0.1.37...carrick-v0.1.38) (2026-06-23)


### Features

* **evals:** JSON output + Tier-A extraction-quality scorer ([#188](https://github.com/daveymoores/carrick/issues/188)) ([f1bd3d1](https://github.com/daveymoores/carrick/commit/f1bd3d1237835ba19c91273e27cc51d36d3e8895))
* **evals:** N-run variance + pass@k/pass^k ([#190](https://github.com/daveymoores/carrick/issues/190)) ([3414ce9](https://github.com/daveymoores/carrick/commit/3414ce98f75fe3b07a55c11c6f128006adf946b4))
* **evals:** Slice 3 store + capture + determinism fixes (resolver guard, scorer retry) ([#192](https://github.com/daveymoores/carrick/issues/192)) ([792bcc2](https://github.com/daveymoores/carrick/commit/792bcc24e6c16cc3e3116b33431436f1335767c6))


### Bug Fixes

* **deps:** bump quinn-proto to 0.11.15 (RUSTSEC-2026-0185) ([#191](https://github.com/daveymoores/carrick/issues/191)) ([76f74a3](https://github.com/daveymoores/carrick/commit/76f74a3af32bf703cbfaee418a37e8efd2be7a03))

## [0.1.37](https://github.com/daveymoores/carrick/compare/carrick-v0.1.36...carrick-v0.1.37) (2026-06-20)


### Features

* **extraction:** call_kind classification field (groundwork, [#129](https://github.com/daveymoores/carrick/issues/129)) ([359773e](https://github.com/daveymoores/carrick/commit/359773e41f46826819a50358ece6ea1abf6a7ab3))

## [0.1.36](https://github.com/daveymoores/carrick/compare/carrick-v0.1.35...carrick-v0.1.36) (2026-06-19)


### Bug Fixes

* **scanner:** extraction determinism + signature fidelity ([#183](https://github.com/daveymoores/carrick/issues/183)) ([9e5c837](https://github.com/daveymoores/carrick/commit/9e5c8373a15766aca1b9e5f4692588fefcdd657f))

## [0.1.35](https://github.com/daveymoores/carrick/compare/carrick-v0.1.34...carrick-v0.1.35) (2026-06-18)


### Documentation

* clarify ts_check is the active compatibility checker, not legacy ([#164](https://github.com/daveymoores/carrick/issues/164)) ([41f1453](https://github.com/daveymoores/carrick/commit/41f145300c0927ce5ab6fa8d13bbd15b7d5e0188))

## [0.1.34](https://github.com/daveymoores/carrick/compare/carrick-v0.1.33...carrick-v0.1.34) (2026-06-18)


### Bug Fixes

* fail fast on LLM quota exhaustion instead of 20-minute backoff storm ([#177](https://github.com/daveymoores/carrick/issues/177)) ([ab14e44](https://github.com/daveymoores/carrick/commit/ab14e44ea2078d40a65511c4d30a9c98094a50e3))

## [0.1.33](https://github.com/daveymoores/carrick/compare/carrick-v0.1.32...carrick-v0.1.33) (2026-06-18)


### Features

* **scanner:** emit dashboard badge + link placeholders in PR comments ([#176](https://github.com/daveymoores/carrick/issues/176)) ([cd17216](https://github.com/daveymoores/carrick/commit/cd172165138608ce64a127da187e9277934e9644))

## [0.1.32](https://github.com/daveymoores/carrick/compare/carrick-v0.1.31...carrick-v0.1.32) (2026-06-17)


### Features

* **scanner:** recognize navigator.sendBeacon as an HTTP POST call ([62a77d7](https://github.com/daveymoores/carrick/commit/62a77d76fab84b200ab9e518ebfd76dc0fb64975))


### Bug Fixes

* **scanner:** address Copilot review feedback from [#163](https://github.com/daveymoores/carrick/issues/163), [#171](https://github.com/daveymoores/carrick/issues/171), [#145](https://github.com/daveymoores/carrick/issues/145) ([#172](https://github.com/daveymoores/carrick/issues/172)) ([088c532](https://github.com/daveymoores/carrick/commit/088c532071cb6107b492ca1468767f03bd956c98))
* **scanner:** type-extraction fidelity quick wins — request-body cast unwrap + defaulted-union params ([1aff754](https://github.com/daveymoores/carrick/commit/1aff754b674cbd6fb3a97c2fbe17f2ec07c72e1d))

## [0.1.31](https://github.com/daveymoores/carrick/compare/carrick-v0.1.30...carrick-v0.1.31) (2026-06-17)


### Bug Fixes

* **action:** stop 404 body poisoning the release download URL ([#160](https://github.com/daveymoores/carrick/issues/160)) ([6de05f7](https://github.com/daveymoores/carrick/commit/6de05f798e43673828be27e4eab80afa6d840597))

## [0.1.30](https://github.com/daveymoores/carrick/compare/carrick-v0.1.29...carrick-v0.1.30) (2026-06-12)


### Features

* **agents:** route the LLM pipeline by protocol ([ef30fac](https://github.com/daveymoores/carrick/commit/ef30facee4bbc3b888e43417ee99950f62a24471))
* **graphql:** deterministic GraphQL contract extraction and matching ([5720bed](https://github.com/daveymoores/carrick/commit/5720bed18d8b3548b9175a7fbe2da92a9d03439f))
* multi-protocol contract indexing — GraphQL, Socket.IO, protocol-routed pipeline ([7a174bc](https://github.com/daveymoores/carrick/commit/7a174bcca15e071290c07e06fac10693f4133311))
* multi-protocol scanner expansion + cloud-protocol companions ([#158](https://github.com/daveymoores/carrick/issues/158)) ([90bf128](https://github.com/daveymoores/carrick/commit/90bf128b4b87affa5db6eea6a2c91b7fbc5b70c1))
* **socket:** deterministic Socket.IO contract extraction and matching ([9d7451f](https://github.com/daveymoores/carrick/commit/9d7451ff1b2e150d9451c19a9309f870d58eb703))


### Bug Fixes

* close scanner failure points — cloud resilience, fail-loud scans, degradation surfacing ([#152](https://github.com/daveymoores/carrick/issues/152)) ([b2f380e](https://github.com/daveymoores/carrick/commit/b2f380e3ed494a3a0cfe52f56e46ce9be0d51418))
* close type-extraction gaps confirmed by gap-regression tests ([#150](https://github.com/daveymoores/carrick/issues/150)) ([fd869dc](https://github.com/daveymoores/carrick/commit/fd869dc82e03e189d5a9ae814ff6583a1aa3ec30))


### Refactoring

* key endpoints and calls by protocol-tagged OperationKey ([b2ccbac](https://github.com/daveymoores/carrick/commit/b2ccbac034f9f3115cbd6327f138a4e436c282eb))
* key type-manifest entries by OperationKey across Rust and ts_check ([69d78d6](https://github.com/daveymoores/carrick/commit/69d78d6fe4fb822bd07e08c6de6d9a8c7f7015c2))


### Documentation

* **research:** cite mock-LLM fixture harness as protocol-phase regression net ([77a6e62](https://github.com/daveymoores/carrick/commit/77a6e62493652272c0bb297451df118d99c43092))
* **research:** deep dive on multi-protocol expansion (GraphQL, WebSockets, queues) ([42a9ccd](https://github.com/daveymoores/carrick/commit/42a9ccd9e369ba9161d9ee81418ea94e618468cd))
* **research:** drop compat ceremony from protocol expansion plan, add MVP brittleness guardrails ([e68447c](https://github.com/daveymoores/carrick/commit/e68447caf79d4bc679609627d8b9dc5079041dfe))
* **research:** protocol-routed LLM prompts design ([ccd35a8](https://github.com/daveymoores/carrick/commit/ccd35a8623d6bb11490675952365f7014a14b279))

## [0.1.29](https://github.com/daveymoores/carrick/compare/carrick-v0.1.28...carrick-v0.1.29) (2026-06-06)


### Bug Fixes

* key uploads by service; drop false-positive call extractions ([#143](https://github.com/daveymoores/carrick/issues/143)) ([802c5eb](https://github.com/daveymoores/carrick/commit/802c5ebf1327c2deb9c55cdec5b5603a5bc6bf9c))

## [0.1.28](https://github.com/daveymoores/carrick/compare/carrick-v0.1.27...carrick-v0.1.28) (2026-06-06)


### Features

* **intent:** content-hash caching for generate-intent ([#139](https://github.com/daveymoores/carrick/issues/139)) ([78e1f2a](https://github.com/daveymoores/carrick/commit/78e1f2a465a27c46ce8e85f38cfbea7c264e9505))

## [0.1.27](https://github.com/daveymoores/carrick/compare/carrick-v0.1.26...carrick-v0.1.27) (2026-06-04)


### Features

* **file-based-routing:** add Astro convention + real Next.js/Astro fixtures ([#131](https://github.com/daveymoores/carrick/issues/131)) ([4e0066c](https://github.com/daveymoores/carrick/commit/4e0066c944eb14445134eb8715186597c160af8a))
* multi-service (monorepo) support in carrick.json ([#135](https://github.com/daveymoores/carrick/issues/135)) ([a674cef](https://github.com/daveymoores/carrick/commit/a674cef500a85b933a54fa410cc99bc102af65c3))

## [0.1.26](https://github.com/daveymoores/carrick/compare/carrick-v0.1.25...carrick-v0.1.26) (2026-06-03)


### Features

* send workflow run_id with PR comment for cross-repo re-runs ([859fe8b](https://github.com/daveymoores/carrick/commit/859fe8b67d4b3f5b5b884aa78800bb65c3258e62))

## [0.1.25](https://github.com/daveymoores/carrick/compare/carrick-v0.1.24...carrick-v0.1.25) (2026-06-02)


### Features

* post PR drift comments from the cloud GitHub App ([8181c35](https://github.com/daveymoores/carrick/commit/8181c3508d4c54da9e4951a0194a67e9b33dec8a))

## [0.1.24](https://github.com/daveymoores/carrick/compare/carrick-v0.1.23...carrick-v0.1.24) (2026-05-31)


### Features

* framework-agnostic file-based routing ([#126](https://github.com/daveymoores/carrick/issues/126)) ([7939fe4](https://github.com/daveymoores/carrick/commit/7939fe42a5fa7dd4be1254614a3a49cf59e028b9))


### Performance

* **scanner:** parallelize file analysis and fix matching/extraction correctness ([#124](https://github.com/daveymoores/carrick/issues/124)) ([72b3ff1](https://github.com/daveymoores/carrick/commit/72b3ff1ed1912763aed0521ba4759bbc33bb66dd))

## [0.1.23](https://github.com/daveymoores/carrick/compare/carrick-v0.1.22...carrick-v0.1.23) (2026-05-29)


### Features

* **action:** keyless uploads via GitHub Actions OIDC ([#119](https://github.com/daveymoores/carrick/issues/119)) ([b166033](https://github.com/daveymoores/carrick/commit/b1660331078df0623223576b41a414d7a76bc230))

## [0.1.22](https://github.com/daveymoores/carrick/compare/carrick-v0.1.21...carrick-v0.1.22) (2026-05-29)


### Features

* **parser:** enable jsx parsing for .jsx files ([#114](https://github.com/daveymoores/carrick/issues/114)) ([77d1c1d](https://github.com/daveymoores/carrick/commit/77d1c1dbe0919854b02012046ed994ace088315c))
* **scanner:** ship function argument + return types to MCP ([#113](https://github.com/daveymoores/carrick/issues/113)) ([2bfd4b0](https://github.com/daveymoores/carrick/commit/2bfd4b09d31caf3df75a4f9c978c6adf61afbb3b))
* typed function signatures (scanner + sidecar) ([#118](https://github.com/daveymoores/carrick/issues/118)) ([46ee76c](https://github.com/daveymoores/carrick/commit/46ee76cbf216e04ae339993b55c68d1e5f756d31))

## [0.1.21](https://github.com/daveymoores/carrick/compare/carrick-v0.1.20...carrick-v0.1.21) (2026-05-10)


### Bug Fixes

* **intent:** generate intents in incremental path ([#110](https://github.com/daveymoores/carrick/issues/110)) ([#111](https://github.com/daveymoores/carrick/issues/111)) ([c2d5e1c](https://github.com/daveymoores/carrick/commit/c2d5e1c1204a4942f0d23bec5268d507d6c1db8e))
* **test:** integration parser counts endpoints from new "Indexed" header ([#108](https://github.com/daveymoores/carrick/issues/108)) ([de13909](https://github.com/daveymoores/carrick/commit/de13909c6d06559fc168c4a03f1dc475822da6ba))

## [0.1.20](https://github.com/daveymoores/carrick/compare/carrick-v0.1.19...carrick-v0.1.20) (2026-05-07)


### Bug Fixes

* **matcher+ux:** trim wrapper chars, surface verified matches, expose stages in CI ([#100](https://github.com/daveymoores/carrick/issues/100)) ([3d52671](https://github.com/daveymoores/carrick/commit/3d52671541c3af7f57e4cb1fc4a9b0cf5caff87e))

## [0.1.19](https://github.com/daveymoores/carrick/compare/carrick-v0.1.18...carrick-v0.1.19) (2026-05-06)


### Bug Fixes

* **formatter+resolver:** missing-endpoint prefix + tsconfig baseUrl resolution ([#95](https://github.com/daveymoores/carrick/issues/95)) ([80d18d8](https://github.com/daveymoores/carrick/commit/80d18d81d099d78c47ffff2b2e2cb83a8844aa91))


### Documentation

* **readme:** include carrick-sibling-updated dispatch trigger in example workflow ([#96](https://github.com/daveymoores/carrick/issues/96)) ([bde20e5](https://github.com/daveymoores/carrick/commit/bde20e5dea18bce968f9e386cd89c1fb46718d2c))

## [0.1.18](https://github.com/daveymoores/carrick/compare/carrick-v0.1.17...carrick-v0.1.18) (2026-05-06)


### Features

* **observability:** emit X-Carrick-Run-Id on every cloud call ([#93](https://github.com/daveymoores/carrick/issues/93)) ([6d17ea5](https://github.com/daveymoores/carrick/commit/6d17ea5ea414454220ea2d517387e4ff96adef57))

## [0.1.17](https://github.com/daveymoores/carrick/compare/carrick-v0.1.16...carrick-v0.1.17) (2026-05-06)


### Bug Fixes

* **logging:** unblock CI log uploads and improve diagnostics ([#91](https://github.com/daveymoores/carrick/issues/91)) ([35d3900](https://github.com/daveymoores/carrick/commit/35d390002baa72647977abb02d357f534870862f))

## [0.1.16](https://github.com/daveymoores/carrick/compare/carrick-v0.1.15...carrick-v0.1.16) (2026-05-04)


### Bug Fixes

* **release:** tag v1 from github.sha instead of release tag name ([#89](https://github.com/daveymoores/carrick/issues/89)) ([7fefe17](https://github.com/daveymoores/carrick/commit/7fefe1776d061a83cb3888e02b9fba3bf0ae7734))

## [0.1.15](https://github.com/daveymoores/carrick/compare/carrick-v0.1.14...carrick-v0.1.15) (2026-05-04)


### Bug Fixes

* **release:** handle release-please component-prefixed tags in v1 guard ([#87](https://github.com/daveymoores/carrick/issues/87)) ([f2a57b1](https://github.com/daveymoores/carrick/commit/f2a57b1cf100772b01051fa136e0ff15cf4890aa))

## [0.1.14](https://github.com/daveymoores/carrick/compare/carrick-v0.1.13...carrick-v0.1.14) (2026-05-04)


### CI/CD

* **release:** force-update [@v1](https://github.com/v1) moving tag on every stable release ([#85](https://github.com/daveymoores/carrick/issues/85)) ([b0fd90b](https://github.com/daveymoores/carrick/commit/b0fd90bafe74642453910cb32ded3c77f02e3d2b))

## [0.1.13](https://github.com/daveymoores/carrick/compare/carrick-v0.1.12...carrick-v0.1.13) (2026-05-04)


### Features

* drop carrick-org input; cloud derives org from API key ([#83](https://github.com/daveymoores/carrick/issues/83)) ([e133297](https://github.com/daveymoores/carrick/commit/e1332974329dbf34f96a8cd607669469c033fbb2))

## [0.1.12](https://github.com/daveymoores/carrick/compare/carrick-v0.1.11...carrick-v0.1.12) (2026-05-03)


### Features

* split lambdas + LLM prompts to carrick-cloud ([#74](https://github.com/daveymoores/carrick/issues/74)) ([52e1ecb](https://github.com/daveymoores/carrick/commit/52e1ecbd1b571c8925b457ca0f85232a8f176614))

## [0.1.11](https://github.com/daveymoores/carrick/compare/carrick-v0.1.10...carrick-v0.1.11) (2026-05-01)


### Bug Fixes

* **deps:** clear npm Dependabot alerts (lockfile-only) ([#73](https://github.com/daveymoores/carrick/issues/73)) ([35c7656](https://github.com/daveymoores/carrick/commit/35c7656df0a0267e03ec02f921d7252058b39ff7))


### Documentation

* add service map visualization implementation brief ([08c1d02](https://github.com/daveymoores/carrick/commit/08c1d02dcbca9e79365b865c7d774a06540af295))

## [0.1.10](https://github.com/daveymoores/carrick/compare/carrick-v0.1.9...carrick-v0.1.10) (2026-04-20)


### Bug Fixes

* **deps:** clear security audit findings ([#68](https://github.com/daveymoores/carrick/issues/68)) ([37a3d24](https://github.com/daveymoores/carrick/commit/37a3d24b89f9a6fe4e50f2a014a18d812f5928cb))

## [0.1.9](https://github.com/daveymoores/carrick/compare/carrick-v0.1.8...carrick-v0.1.9) (2026-04-20)


### Features

* framework coverage for Koa, Fastify, Hapi, NestJS, Hono ([65a060a](https://github.com/daveymoores/carrick/commit/65a060a39eb1796ef539ea914435fbc7e69f0ce5))


### Documentation

* add growth playbook ([e7ea644](https://github.com/daveymoores/carrick/commit/e7ea644c1e40ec2e995a6305aef31312d2dd9be2))

## [0.1.8](https://github.com/daveymoores/carrick/compare/carrick-v0.1.7...carrick-v0.1.8) (2026-04-09)


### Features

* add --no-cache flag to skip incremental analysis ([#63](https://github.com/daveymoores/carrick/issues/63)) ([f81c53c](https://github.com/daveymoores/carrick/commit/f81c53c63700a274216d0d77aa7f492601929230))

## [0.1.7](https://github.com/daveymoores/carrick/compare/carrick-v0.1.6...carrick-v0.1.7) (2026-04-06)


### Features

* structured logging with tracing, spinners, and S3 log upload ([#60](https://github.com/daveymoores/carrick/issues/60)) ([e56363b](https://github.com/daveymoores/carrick/commit/e56363bd68c6e41c5567e594f547dbfc65576c22))

## [0.1.6](https://github.com/daveymoores/carrick/compare/carrick-v0.1.5...carrick-v0.1.6) (2026-04-06)


### Features

* function intent discovery via LLM-generated descriptions ([#57](https://github.com/daveymoores/carrick/issues/57)) ([97cd3ff](https://github.com/daveymoores/carrick/commit/97cd3ff18941f4b4b2cf0bc33180fe2226bec2b6))

## [0.1.5](https://github.com/daveymoores/carrick/compare/carrick-v0.1.4...carrick-v0.1.5) (2026-04-03)


### Features

* per-endpoint resolved type definitions via compiler ([#51](https://github.com/daveymoores/carrick/issues/51)) ([cd1b8e2](https://github.com/daveymoores/carrick/commit/cd1b8e255fd44fad32146dc8e43b9c42b59e3896))

## [0.1.4](https://github.com/daveymoores/carrick/compare/carrick-v0.1.3...carrick-v0.1.4) (2026-03-29)


### Bug Fixes

* MCP server type safety, bug fixes, and test coverage ([#43](https://github.com/daveymoores/carrick/issues/43)) ([cc80d27](https://github.com/daveymoores/carrick/commit/cc80d27fda58b4946bf38313b84d45dd70e1fa2e))
* remove broken "Test Published Action" workflow ([a50fd70](https://github.com/daveymoores/carrick/commit/a50fd70f0d768652a47df8bc5d60a037421a4168)), closes [#44](https://github.com/daveymoores/carrick/issues/44)
* rename job from "Test Published Action" to "Test Action" ([3de4ef7](https://github.com/daveymoores/carrick/commit/3de4ef79c3335e7ccbf754cf187bf8cce7f15ad2))
* use local action ref and maintain floating v1 tag ([577c872](https://github.com/daveymoores/carrick/commit/577c87295c896b09202932cd084f71ceddf64ab0)), closes [#44](https://github.com/daveymoores/carrick/issues/44)

## [0.1.3](https://github.com/daveymoores/carrick/compare/carrick-v0.1.2...carrick-v0.1.3) (2026-03-23)


### Features

* incremental diff-based analysis with per-file LLM caching ([94b456a](https://github.com/daveymoores/carrick/commit/94b456a6f5930b9b42d1e91dd622d43bc8759565))
* incremental diff-based analysis with per-file LLM caching ([68281dd](https://github.com/daveymoores/carrick/commit/68281dd1984ddacb4a4431c40b9b0577e1bf7edb))


### Bug Fixes

* use repo_path for commit hash and deterministic package.json hashing ([fd792d4](https://github.com/daveymoores/carrick/commit/fd792d466920c440c7228c363ca98aaf4a56772a))
* use std::env::temp_dir() instead of hardcoded /tmp path ([75a7600](https://github.com/daveymoores/carrick/commit/75a7600847a54916547513bc1166bcc2bd17abf7))

## [0.1.2](https://github.com/daveymoores/carrick/compare/carrick-v0.1.1...carrick-v0.1.2) (2026-03-23)


### Features

* add MCP server for AI agent access to cross-repo API data ([1be5314](https://github.com/daveymoores/carrick/commit/1be53144c75862439c716973938267b8f05297b9))
* deploy MCP server as Lambda behind API Gateway ([f5cca06](https://github.com/daveymoores/carrick/commit/f5cca06d23c770201aacf7275ed718cd6f61400c))
* MCP server with Lambda deployment ([0d93f7e](https://github.com/daveymoores/carrick/commit/0d93f7e1ddcf372af5a3b36739c9c6c501df3aba))


### Bug Fixes

* **action:** use GitHub API to resolve release download URL ([e74f22d](https://github.com/daveymoores/carrick/commit/e74f22d9d7250b304bf3416d08da27968c2d7f24))
* address PR review feedback ([63e19e3](https://github.com/daveymoores/carrick/commit/63e19e3e8784c75cbdee488c411874bb2a619c4e))

## [0.1.1](https://github.com/daveymoores/carrick/compare/carrick-v0.1.0...carrick-v0.1.1) (2026-03-08)


### Features

* 3 times retry for gemini call ([3c15b9b](https://github.com/daveymoores/carrick/commit/3c15b9bc31d12059cd9d04949c8cca3912d0ddc6))
* add AST-verified wrapper unwrapping registry ([87f519a](https://github.com/daveymoores/carrick/commit/87f519afe1d79aed1adbd88f95c685bf82338b61))
* add basic request/response comparison ([9debc30](https://github.com/daveymoores/carrick/commit/9debc30918190572db7daf35758b3fa6c45ea498))
* add comprehensive test coverage and testing infrastructure ([6ab65f8](https://github.com/daveymoores/carrick/commit/6ab65f87d6e9d10e75dc904a3a302bae193fac9b))
* add comprehensive test coverage and testing infrastructure ([2e1990a](https://github.com/daveymoores/carrick/commit/2e1990ae74596c55120cea021137adeab0561f9b))
* add config file for identifying env vars and absolute paths ([726ee8e](https://github.com/daveymoores/carrick/commit/726ee8e4d5f653538fcb57fe90de31a309606635))
* add dependency checking ([5e79e7a](https://github.com/daveymoores/carrick/commit/5e79e7a4c8d8a0b570d188769fae3f9450c89d5b))
* add dependency checking ([f3f8cc7](https://github.com/daveymoores/carrick/commit/f3f8cc73b0fa3c54134862cf22bd9593b01660cf))
* add evidence fields to analysis schema ([7fb7576](https://github.com/daveymoores/carrick/commit/7fb75762b9c5555ac1bb67200c6dc928299ce859))
* add evidence to manifests and reports ([e2986fe](https://github.com/daveymoores/carrick/commit/e2986fe24015bd61e9f0dbbac06ec2f11fa2a5d0))
* Add FileAnalyzerAgent for file-centric analysis ([3f939bf](https://github.com/daveymoores/carrick/commit/3f939bf4aedec881672f892395c62c0426cf1d5b))
* Add FileOrchestrator for file-centric processing workflow ([fb288b7](https://github.com/daveymoores/carrick/commit/fb288b7d9076f337a2d26fe59cb875af6150ab7a))
* add github action scaffolding ([6f1cc42](https://github.com/daveymoores/carrick/commit/6f1cc428772141a91464cc94e7dee24fcc54175f))
* add json enum type ([88e5c0f](https://github.com/daveymoores/carrick/commit/88e5c0fa858ba6fdf7b4afc40eaa29d11e12d6b6))
* add lambda client ([d74a7bb](https://github.com/daveymoores/carrick/commit/d74a7bb70a360a922f8fdfa39c9c641848b47170))
* Add mock response generation for file analysis schema ([6ee3d33](https://github.com/daveymoores/carrick/commit/6ee3d337d61a6f5152b77f608582203065028863))
* add prompt for agent ([33f5f05](https://github.com/daveymoores/carrick/commit/33f5f051e3791ba0faaf9995d64a7751e45443f4))
* Add response type extraction to file-centric analysis ([5fbc40b](https://github.com/daveymoores/carrick/commit/5fbc40bab27352598c4a68c73fa4e29c4774ba43))
* add stable candidate ids and spans ([2a428c5](https://github.com/daveymoores/carrick/commit/2a428c5e38218d8293e9aa160dbab34411de2ac5))
* Add SWC Scanner (AST Gatekeeper) for file-centric analysis ([49e3462](https://github.com/daveymoores/carrick/commit/49e3462975a77f52c216c732a7335b3aaab90b4b))
* add URL normalization for cross-service endpoint matching (P0/P1 complete) ([15a42d1](https://github.com/daveymoores/carrick/commit/15a42d1b67c46c191b96aaf73b5d7de0a1b7be12))
* adding gemini lambda ([d6e2058](https://github.com/daveymoores/carrick/commit/d6e2058c3c132a4c776ec2b976f5c58876740bc7))
* adding gemini lambda ([fdac28a](https://github.com/daveymoores/carrick/commit/fdac28aae7202da2cad5e6020ad8f2b014132518))
* adding gemini service for service calls ([1121322](https://github.com/daveymoores/carrick/commit/11213224300502428b3bbf78430fef240c1d156c))
* adding more complex service definitions ([8a22a03](https://github.com/daveymoores/carrick/commit/8a22a03b24d15112c5ffe46a9ba25e4d261f0cdf))
* adding more realistic services and calls ([520c76e](https://github.com/daveymoores/carrick/commit/520c76e98dd560464a84819dc1ee559b23a1fe4b))
* adding research document ([3bf4d34](https://github.com/daveymoores/carrick/commit/3bf4d3489f776e2a69d4ede2a0cd65f459b05ffb))
* adding response types for inline functions ([aece321](https://github.com/daveymoores/carrick/commit/aece3217a1b46be901a420019c86c07ce6a0805d))
* align manifest schema and type pipeline ([5f52ef9](https://github.com/daveymoores/carrick/commit/5f52ef9c64402d2d70398fdc1160efdcef2b7a6c))
* allow nested app and routers ([978d779](https://github.com/daveymoores/carrick/commit/978d77979555623958b8b246ae3e68d3225bea49))
* allow router and app nested use calls ([963d9cc](https://github.com/daveymoores/carrick/commit/963d9cc11840afba5a73718fe2b33a27970fdc09))
* allow usage of env vars in template strings and definitions outside of the strings ([2b9c418](https://github.com/daveymoores/carrick/commit/2b9c418dd62d6461a434eca35045e960ed8ac45b))
* analyze response and requests ([3caf58b](https://github.com/daveymoores/carrick/commit/3caf58bbf6a1424ef5b928b9ce490b19267ba130))
* better output ([81a6ebf](https://github.com/daveymoores/carrick/commit/81a6ebff52a3b0ae12bb07547803ae6e77b06532))
* better output ([2448aab](https://github.com/daveymoores/carrick/commit/2448aabd23776b137ea2367ad73a7018885da369))
* check for calls to endpoints with :params ([8a16a8b](https://github.com/daveymoores/carrick/commit/8a16a8babfaf9ef90ed0820572176ae52189665f))
* cloud storage ([4754c68](https://github.com/daveymoores/carrick/commit/4754c687743c5f98c13e1c9296941b71c4bbcae4))
* cloud storage ([613aabd](https://github.com/daveymoores/carrick/commit/613aabdd5d86862445c7690959ec12212853042f))
* correct route matching ([c0b3985](https://github.com/daveymoores/carrick/commit/c0b39853d409fb1a2ccbd0a4db5f90990206d916))
* create full type files ([73894dc](https://github.com/daveymoores/carrick/commit/73894dc7d374c88e6d4ac84389a286430123ca7f))
* create package.json for temp type checking ([390b322](https://github.com/daveymoores/carrick/commit/390b32267b30664e3970b5a4968ba51b160983af))
* creating a minimal tsconfig for type checking in CI runs ([7c3e1cd](https://github.com/daveymoores/carrick/commit/7c3e1cda880075c2c14a1b6286b542a082a7a60e))
* dedupe cals to prevent duplicate warnings ([2fdfd27](https://github.com/daveymoores/carrick/commit/2fdfd276054f0cc73574b0978b89a4cfee29f1ea))
* default tsconfig ([652c963](https://github.com/daveymoores/carrick/commit/652c963703a9754d8192130398ee07e5cab2e2f8))
* define ApiEndpointDetails ([57ca7a8](https://github.com/daveymoores/carrick/commit/57ca7a8b848e9f19e20328db44eece57e222a11e))
* design Compiler Sidecar architecture for robust type extraction ([1f52f9c](https://github.com/daveymoores/carrick/commit/1f52f9cd86c9cc03279a99b858d4207088b497f7))
* different type extraction ([9d6c95e](https://github.com/daveymoores/carrick/commit/9d6c95e0f88257f266ee528a77fc84dd78b7f7af))
* enhance mock mode with intelligent response generation ([df28aff](https://github.com/daveymoores/carrick/commit/df28aff381698da05ef7ddff191426ad3f31d400))
* extract and parse type information ([e8715e9](https://github.com/daveymoores/carrick/commit/e8715e97b2e269107af2d590006be40e1dcdb87c))
* extracting types ([5a0f572](https://github.com/daveymoores/carrick/commit/5a0f5723b5e49dea66cde67f1e9beca5de9d91ea))
* find dynamic route paths ([dffe253](https://github.com/daveymoores/carrick/commit/dffe25361551c04fd932ff412c9c608322b6b923))
* find dynamic route paths ([3348e11](https://github.com/daveymoores/carrick/commit/3348e115817e1dc6f2aaa3eba9834772534cd8a0))
* fix formatting ([8dba3ea](https://github.com/daveymoores/carrick/commit/8dba3ea996a86f721d826a9594d6c973c29399c8))
* fix issues after rebase ([7df2ddc](https://github.com/daveymoores/carrick/commit/7df2ddc7ab52d34abc90842b1c862e93cbb76ed9))
* fix matchit matching ([f745a1f](https://github.com/daveymoores/carrick/commit/f745a1f0cd7a87ffca7404f3e365ccadccb01397))
* fix proxy ([99d667e](https://github.com/daveymoores/carrick/commit/99d667e270d806898b30207627427a3890316e59))
* fixing warnings ([7ea8193](https://github.com/daveymoores/carrick/commit/7ea819349cded12485d1b8fae9a4b31249478691))
* formatting ([b9474cb](https://github.com/daveymoores/carrick/commit/b9474cbc567df793bec390a42d574d5d685faee6))
* function parsing and response body reading ([d513e1f](https://github.com/daveymoores/carrick/commit/d513e1f0127ede8192009f6a43d7229dba46a756))
* generating unique type files in CI mode ([1f7515d](https://github.com/daveymoores/carrick/commit/1f7515d110a145687dd062341e8e9613f5b10d43))
* get request and response type into analyser ([2f890cc](https://github.com/daveymoores/carrick/commit/2f890cc7011abdb9a3d0d603e5dc97af0eef1e39))
* getting correctly prefixed output type files ([28c818e](https://github.com/daveymoores/carrick/commit/28c818e71911a9c66b2d437ccfb8b6cb1d8074b6))
* getting repo names for type output file name ([a749f00](https://github.com/daveymoores/carrick/commit/a749f0057e583ba3f52f1785f5007214d2b13277))
* hard code gemini model variant ([5d51542](https://github.com/daveymoores/carrick/commit/5d515429707913787e08401d267694ef53afd919))
* implement fetch-to-json call correlation for consumer type matching ([d664582](https://github.com/daveymoores/carrick/commit/d6645826740ee9f76e204e1894b839536a47b9a1))
* improve env var classification guidance for cross-repo matching ([42ddcc2](https://github.com/daveymoores/carrick/commit/42ddcc2a08cb51eb2b09b5a03c36b52eb7e5757b))
* improve llm extraction ([40da714](https://github.com/daveymoores/carrick/commit/40da714da889c36610cefa768a4f9a6f76627141))
* improving prompt to extract the types more accurately ([1169965](https://github.com/daveymoores/carrick/commit/116996555fde0579c643ef568c1432fdf5b4fa08))
* include call-chain context in SWC candidate hints ([530e831](https://github.com/daveymoores/carrick/commit/530e831d5f47cbac1d9bf337784f30539c344de2))
* increment consumer types to prevent duplicates ([13c4c43](https://github.com/daveymoores/carrick/commit/13c4c438bcfa22c524e7dd0ad66be6d0ec3f1cae))
* Integrate SWC Scanner as Gatekeeper in FileOrchestrator ([78ba73b](https://github.com/daveymoores/carrick/commit/78ba73b244ccf7f1ada541aaa61981a2cd52131c))
* make action ref v1 ([fb2aa7a](https://github.com/daveymoores/carrick/commit/fb2aa7ab24d96e7cad291ebba4d136699e6933ba))
* make sure :params matches dynamic strings ([0675481](https://github.com/daveymoores/carrick/commit/0675481a76d112d8f2b0fcd97d6c6f8c69f17ec0))
* make typecheck output less brittle ([1455a3d](https://github.com/daveymoores/carrick/commit/1455a3d4e30ac2167707a06ab582e4f1a8a3285d))
* making test-repo a real project ([5eec320](https://github.com/daveymoores/carrick/commit/5eec3204fce23cbb60b86b97334b8eef177a7490))
* move to span-based type inference requests ([0184680](https://github.com/daveymoores/carrick/commit/0184680643e85dfa091e5c2357b2364774afa886))
* move type check into seperate script at the end ([f8feee1](https://github.com/daveymoores/carrick/commit/f8feee1936990d99512b9ec3f6f5bdb1dc2917fd))
* moving shared functionality into extractor trait and adding analyzer struct ([316100d](https://github.com/daveymoores/carrick/commit/316100dba81cb9023d6cd1bc3c3979ae72516795))
* moving to single lambda ([ee67452](https://github.com/daveymoores/carrick/commit/ee674526d18d94d788c8638100ad99b009b48ca2))
* Multi-Agent Framework-Agnostic Analysis System ([ac18a36](https://github.com/daveymoores/carrick/commit/ac18a363af8ad9e8b9b499ce28e17d3884b514b0))
* omit some type errors ([cae2016](https://github.com/daveymoores/carrick/commit/cae2016bc3e7175679e1b822f5b37cc8bc6c06f9))
* only upload on main ([01ce3ed](https://github.com/daveymoores/carrick/commit/01ce3ed6195228b94a2f6b71a290cbeaef6d1d3a))
* output action ([da16ce5](https://github.com/daveymoores/carrick/commit/da16ce5012ac2b61e4d687c5b038957a53fedb44))
* output action ([bb33bb6](https://github.com/daveymoores/carrick/commit/bb33bb6a04a5c2891584b4d5dcbc62abaab2a413))
* pass structured candidate context to analyzer ([f6225aa](https://github.com/daveymoores/carrick/commit/f6225aaf342f56125d37c3ff64eb62c18f8a1c1b))
* **phase0:** add comprehensive debug logging and validate multi-agent system ([c7cdbc7](https://github.com/daveymoores/carrick/commit/c7cdbc727a0e72122988937a8aff3ce34cb395c8))
* populate config accurately ([d84dfea](https://github.com/daveymoores/carrick/commit/d84dfea625b6c1ba314ef8dc35790ec40608077e))
* prefix routers and apps with repo name ([e29cd7a](https://github.com/daveymoores/carrick/commit/e29cd7af964bd79ba5b335ade93558a8518acece))
* prevent duplicate routes and type aliases ([78d97ea](https://github.com/daveymoores/carrick/commit/78d97ea291c28fc36afb43bd3c758a3dcef05306))
* prevent duplicate type names ([f1007ad](https://github.com/daveymoores/carrick/commit/f1007adfad36d5842b408559bc21747b0441db1a))
* prevent duplicates for env ([e7cf173](https://github.com/daveymoores/carrick/commit/e7cf1739db0c7ce794378a9101a56826e9055d3d))
* prevent gemini call when pulling metadata from aws ([aa3cf67](https://github.com/daveymoores/carrick/commit/aa3cf67b6b7af3d6750cf42dac8759e5dc4f9b1a))
* prevent race condition with s3 downloads ([1a85f57](https://github.com/daveymoores/carrick/commit/1a85f57c3854c10325ea0695c536c34f5f6d1b29))
* prevent removal of packages file too early ([5c94208](https://github.com/daveymoores/carrick/commit/5c942080315a7249cfe56d328ae306c8181527b9))
* process missing types of type nodes ([01d9edb](https://github.com/daveymoores/carrick/commit/01d9edb8c8627f48e16b5ad8c879083e7ab2b2fc))
* recurrsively find fetch statements ([9e1ffc7](https://github.com/daveymoores/carrick/commit/9e1ffc791d479ac94c4943a9c6731dc1ebcdbc25))
* reduce delay between triage calls and add terraform instructions into warp md ([8ac63b1](https://github.com/daveymoores/carrick/commit/8ac63b1d5b482d4d2f6f8758131198db1de9eb00))
* refactor of type extraction ([e752b52](https://github.com/daveymoores/carrick/commit/e752b5225aa94be710dba2d5fb1d8219200f7e40))
* refactoring ([7c8328e](https://github.com/daveymoores/carrick/commit/7c8328eb3528f4339ce53c759140d0a58cd2fd51))
* refactoring ci_mode ([2547382](https://github.com/daveymoores/carrick/commit/25473824d422a0d5054df4147b135910d1e68bc1))
* remove output directory ([3c79f4e](https://github.com/daveymoores/carrick/commit/3c79f4e8e24f47a75b3eb0e2b888708c9e4df6bf))
* remove specific type names ([a10b7f5](https://github.com/daveymoores/carrick/commit/a10b7f5415288718121ea03cfec5e4985b02dbd2))
* remove specific type names ([6272f44](https://github.com/daveymoores/carrick/commit/6272f442666c36e47d711d64a9f745171acc16ab))
* remove thinking budget ([5cd3544](https://github.com/daveymoores/carrick/commit/5cd3544b287a97da520173cf77f9374268078edb))
* removing node_modules ([416cd49](https://github.com/daveymoores/carrick/commit/416cd49eb96310f5247a5b6a1989fe930a56d5df))
* report orphaned endpoints ([ab47cd3](https://github.com/daveymoores/carrick/commit/ab47cd3657a6d47b9e188927a493b343ad84a281))
* resolve nested router paths ([1632c1b](https://github.com/daveymoores/carrick/commit/1632c1b28a0248d5eae229899e5a72092b6b8e7d))
* resolving types for fetch and json calls ([78af106](https://github.com/daveymoores/carrick/commit/78af106c2f54a67e35a1cd43e78e4eb448c13122))
* **sidecar:** add deterministic def-use inference for call results ([c0e0918](https://github.com/daveymoores/carrick/commit/c0e09182a519bba6bbbdb0d8341229917a1ed342))
* **sidecar:** Implement Phase 1 - Node.js Type Sidecar ([fb3f06f](https://github.com/daveymoores/carrick/commit/fb3f06f864a77548469b1138c02dcde25c8f602e))
* **sidecar:** Implement Phase 2 - Rust Integration ([c5fd1fa](https://github.com/daveymoores/carrick/commit/c5fd1faf43a71e59190e744e9ba45d16f1886b45))
* **sidecar:** infer request bodies and bundle modules ([4a8ea98](https://github.com/daveymoores/carrick/commit/4a8ea98b2f90d821f2160cf44e6ece3be1cfd8a2))
* **sidecar:** infer types by span instead of line windows ([8cf202d](https://github.com/daveymoores/carrick/commit/8cf202d0abc21f117887dcddc0445183a25ad6c5))
* strip query params when doing path matching between calls and endpoints ([3834e08](https://github.com/daveymoores/carrick/commit/3834e0801cb4f19bf71d7416feccee632b7a8992))
* terraform ([b28f528](https://github.com/daveymoores/carrick/commit/b28f528d4afc9bd2dd09de75d2ca27ea847ae989))
* test for express routers ([3b7064e](https://github.com/daveymoores/carrick/commit/3b7064e04403d9d1ff1c2fb625e8c63429f67b49))
* track different types of function exports ([a74bc92](https://github.com/daveymoores/carrick/commit/a74bc92db6f631e196196129141e44cd889de6b5))
* trying to fix path bug ([664a4f0](https://github.com/daveymoores/carrick/commit/664a4f00919b6526b42d37d4477565da5b4c882d))
* trying to get and resolve type information for request response types ([58b0cf9](https://github.com/daveymoores/carrick/commit/58b0cf999afb004e4ffe5dfe66331fa842f096e5))
* trying to get single lambda to work ([8239307](https://github.com/daveymoores/carrick/commit/8239307ee1845a4678537236adc884ae5f1a06f3))
* trying to match up routers ([14be798](https://github.com/daveymoores/carrick/commit/14be798397ea5a3b67c75f17ae8da3a19024076e))
* type compat check ([72a2c48](https://github.com/daveymoores/carrick/commit/72a2c4875a3eec17710cc94f9c8b2803be704f12))
* **type-checker:** Implement Phase 3 - Type Checker Refactor ([7d0e49c](https://github.com/daveymoores/carrick/commit/7d0e49cc1786e4635450cc6e3c4a105fe87b943f))
* unique response names ([e282f62](https://github.com/daveymoores/carrick/commit/e282f627a4c775970219b1f8114de426ff20d7c8))
* update prompt for more accuracy ([f6a9ada](https://github.com/daveymoores/carrick/commit/f6a9adafb2078d0758b5093b6b86a83f2f5cb3ea))
* update tests for output ([9305f9e](https://github.com/daveymoores/carrick/commit/9305f9e007e3dc4160d1c83e7acb4936ff8e2025))
* uploading individual repo data ([5778c60](https://github.com/daveymoores/carrick/commit/5778c60e809a87252cc8052cc60f52e1674378fb))
* uploading individual repo data correctly but without type files in doc storage ([9c47f92](https://github.com/daveymoores/carrick/commit/9c47f92e064974bd8329b451599a60a483fd4f23))
* using matchit for path matching ([f0b14ae](https://github.com/daveymoores/carrick/commit/f0b14ae3d575b08c6749d2e79b29f76622998e55))
* using matchit for path matching ([bfa5343](https://github.com/daveymoores/carrick/commit/bfa53437610680fb68d1f614540f12048ad39665))
* working lambda ([e8a6dc5](https://github.com/daveymoores/carrick/commit/e8a6dc51f4ed1ab4d20b44df4028d95f5c71ad79))
* working on extracting types from position ([f45fd8c](https://github.com/daveymoores/carrick/commit/f45fd8c54b1f9006945d5e786bc2f8c4b6c69cd9))


### Bug Fixes

* add directory name if not in CI run and improve prompt ([4c23836](https://github.com/daveymoores/carrick/commit/4c23836c7273a8f1ac3fdcfc05cb193288f4b44a))
* Add fallback type search when LLM position is incorrect ([d8f0e92](https://github.com/daveymoores/carrick/commit/d8f0e92add09fdfa5633a1eed756abfd993766c3))
* add logging ([47c75f2](https://github.com/daveymoores/carrick/commit/47c75f251bd7b7eade3523271d82c628651c0e26))
* address all clippy linting warnings and add fmt/clippy to pre-commit hook ([ac34e0f](https://github.com/daveymoores/carrick/commit/ac34e0f1ed8c8a36488e13afd625b536233449ad))
* address Copilot PR review feedback ([be4de85](https://github.com/daveymoores/carrick/commit/be4de85bcdc14f33d864c3f75b3a123221e534e7))
* allow lamdas to paginate dynamo db data ([f56db9d](https://github.com/daveymoores/carrick/commit/f56db9d6ba0a3a74ff70db39cc0a8f67a098c972))
* avoid Response wrappers in type aliases ([dba7f7d](https://github.com/daveymoores/carrick/commit/dba7f7dac9f9d45e9955a49a240e2e188105bc5b))
* **ci:** Node 22 LTS, mock API key, bytes crate vulnerability ([18029f2](https://github.com/daveymoores/carrick/commit/18029f22a5855a3a3a3269803a46b87d5fcaa34b))
* **ci:** sidecar archive path, caching, and consistency fixes ([c68153f](https://github.com/daveymoores/carrick/commit/c68153f1bd582e71d59c659c7d09f1aa7a287256))
* **ci:** update regression test to expect 3 endpoints ([328899a](https://github.com/daveymoores/carrick/commit/328899a9504410481271f83a12d79a1129735948))
* correctly traverse router app relationships ([72e7316](https://github.com/daveymoores/carrick/commit/72e731632fae44ea9bfe80199cf1d2b441645abc))
* dedupe type symbol requests ([de4d8aa](https://github.com/daveymoores/carrick/commit/de4d8aa2cf456149f2808b36fb1b5e70fca6f453))
* duplicate path issue ([e399e50](https://github.com/daveymoores/carrick/commit/e399e5077722024d8378aa8094adda97371bbaa9))
* fix CI regression tests ([7f7b027](https://github.com/daveymoores/carrick/commit/7f7b027877486a1372b24c4053515a0fc151e539))
* fix dependency resolution issue ([4ce7bec](https://github.com/daveymoores/carrick/commit/4ce7bec88dda7e9acfdf71f3eae18be5d29b25c9))
* fix merging of configs ([d29936d](https://github.com/daveymoores/carrick/commit/d29936d70ea213e379ff8ab986bbd44b510053c9))
* fix routing issue ([62e4d90](https://github.com/daveymoores/carrick/commit/62e4d9080554c84d870f6d677bf17c40dd73f834))
* fix s3 file download ([5133b52](https://github.com/daveymoores/carrick/commit/5133b52cf01b08f51c855c61ca28eb7f04cb62b9))
* get repo name in CI ([0a0ad9b](https://github.com/daveymoores/carrick/commit/0a0ad9b81776cad00334830fc4cbfc2517a227c3))
* handle template literal path params in alias generation ([da0221f](https://github.com/daveymoores/carrick/commit/da0221f4611b1b32bb41c09c0430f4164ba9fe06))
* human-readable type names in output, filter non-HTTP endpoint methods ([7038ca2](https://github.com/daveymoores/carrick/commit/7038ca2757552fa63ecfb587cee585008f8f3f84))
* improve cross-repo type matching ([ed3a523](https://github.com/daveymoores/carrick/commit/ed3a523a8b519d9500f48687a011d04053736b05))
* install deps correctly ([965c5a1](https://github.com/daveymoores/carrick/commit/965c5a1f15db41f5ee4a14e5a1922d84e400b142))
* missing gemini key from release ([4d1fe49](https://github.com/daveymoores/carrick/commit/4d1fe496707f446eb47384ad5e147315601cd6d3))
* **mount_graph:** fix alias detection to use exact location match ([8337196](https://github.com/daveymoores/carrick/commit/8337196c40a14171acd348202590eee4a0086c81))
* **mount_graph:** resolve nested router path resolution with name aliases ([a09378b](https://github.com/daveymoores/carrick/commit/a09378ba26d758bbc405d78117d4c6d97a687a71))
* normalize template literal path params to :param style ([810d6d3](https://github.com/daveymoores/carrick/commit/810d6d36a1f80c166fafc204c467b61a4600b4f2))
* **normalizer:** strip backticks leaking from template literals into manifest paths ([ae12c61](https://github.com/daveymoores/carrick/commit/ae12c612488ae91e7ea1400a83c94098257b8405))
* per-file SWC spans, text-based inference fallback, schema cleanup ([5505187](https://github.com/daveymoores/carrick/commit/5505187b84b5753795bcd232c16e0ba5d6d0c146))
* remove warnings ([342c646](https://github.com/daveymoores/carrick/commit/342c64667c62b84b3f240acd6abfd098bf10c174))
* resolve rebase conflicts - remove duplicate MockStorage::new and unused RouteFieldsMap ([f6d434b](https://github.com/daveymoores/carrick/commit/f6d434bbc46f84abd17be37963c12b336e4c50bc))
* routing fix ([feab6d3](https://github.com/daveymoores/carrick/commit/feab6d3f62d349adcba3048f38df2678c823a1cc))
* Sanitize LLM response and use correct startPosition field name ([9d36b71](https://github.com/daveymoores/carrick/commit/9d36b71b36dd2d697c29bb4b0c06294df5871adf))
* **sidecar:** prefer json payload types ([45179f1](https://github.com/daveymoores/carrick/commit/45179f1b9770bef14b5f8f4a0df5d1bdefc23f37))
* **sidecar:** wrong moduleResolution default, false-compatible on tsc failure ([8e86834](https://github.com/daveymoores/carrick/commit/8e86834e2a8eca9a5b3ee95babf7721da92e5304))
* **ts_check:** add @types/node for type-checking script ([4cbc333](https://github.com/daveymoores/carrick/commit/4cbc333bfe9e5d75d37a13b3a401bfdc7f32a6b7))
* **ts_check:** compare unknown types when resolved ([98a63ad](https://github.com/daveymoores/carrick/commit/98a63ad541e21e77f208d7b126b97100ed2c29ae))
* Use SWC AST to compute accurate type positions from line numbers ([0d6464c](https://github.com/daveymoores/carrick/commit/0d6464cbda6203d8396e998a38ae117210de6b51))
* validate type symbols against real imports ([f53f40b](https://github.com/daveymoores/carrick/commit/f53f40be627de9751cb150515698ea592fb4f8e1))


### Refactoring

* add import context to file analyzer prompts ([8730250](https://github.com/daveymoores/carrick/commit/873025075c59e5bdab2d10306c7806cf0df3351f))
* AST-gated file-centric analysis with TypeScript compiler sidecar ([b41ff62](https://github.com/daveymoores/carrick/commit/b41ff6212593487cd7a557a472041004f3376f13))
* file-centric gemini analysis ([4381c3f](https://github.com/daveymoores/carrick/commit/4381c3ff976e7fb29e5fae7ce44a43a6be0b7223))
* Gemini 3 upgrade, manifest validation, route-aware matching ([d8cdcc3](https://github.com/daveymoores/carrick/commit/d8cdcc3b7611afd8e572e390691f28962694c5d3))
* **orchestrator:** SWC span fallback + framework-aware type scrubbing ([8bb543e](https://github.com/daveymoores/carrick/commit/8bb543ed41b8cdb79c42a286903bbddb8337016d))
* **phase4.1:** archive legacy TypeScript type extraction code ([4821432](https://github.com/daveymoores/carrick/commit/48214328c0e97f2ffd4154eb08f4870194b9fbfa))
* **phase4.1:** remove legacy type position code from Rust ([2032a88](https://github.com/daveymoores/carrick/commit/2032a88477e36345b628a2382dfb94ffe41efd21))
* remove dead JSON type comparison code (P2 complete) ([ea06593](https://github.com/daveymoores/carrick/commit/ea06593c47fa3fd2c1e8b36f6f6b6f34b076a49e))
* remove DependencyVisitor (570 lines of dead code) ([a1b36e0](https://github.com/daveymoores/carrick/commit/a1b36e0f463c0f9855daae1a701b158940b21a38))
* remove legacy extraction and normalize URLs ([1669e32](https://github.com/daveymoores/carrick/commit/1669e32f2fa9f2b6a8b48a88763f367b73a9da80))
* Remove old Batch-of-10 orchestration, use AST-Gated File-Centric approach ([8fd8f58](https://github.com/daveymoores/carrick/commit/8fd8f58456c588b93189edee5f46cbff226878e3))
* replace DependencyVisitor with lightweight ImportSymbolExtractor (P4 complete) ([1a62355](https://github.com/daveymoores/carrick/commit/1a623559948b20c119a0170914fe0cfb1cd338a1))
* replace Gemini byte-offset spans with expression text + line number ([5ea222d](https://github.com/daveymoores/carrick/commit/5ea222d91761a19ca7608f226ee34ec6abdcf938))
* **sidecar:** synthetic monorepo stub snapshot ([6a8536d](https://github.com/daveymoores/carrick/commit/6a8536de5d0d1dc50f2a6e0b6a69ab8bdf9cea0d))
* **type-checker:** Remove legacy mode - manifest-only type checking ([8e33cf9](https://github.com/daveymoores/carrick/commit/8e33cf986337de1a174a21c4ede204c59a4fca06))
* wire sidecar type resolution ([f19ab8a](https://github.com/daveymoores/carrick/commit/f19ab8aafdc19fdd95850c1de75e89e293a5d3ab))


### Performance

* **framework-guidance:** flatten JSON schemas for parallel LLM execution ([e822daa](https://github.com/daveymoores/carrick/commit/e822daad69cda8ac3985d61b0cbb7e43c77be4e4))


### Documentation

* add analysis of persistent bugs and architectural gaps ([9cd4b49](https://github.com/daveymoores/carrick/commit/9cd4b49f241042fea029882b0eb13000db3ab28c))
* Add architecture documentation for file-centric analysis ([e31d413](https://github.com/daveymoores/carrick/commit/e31d413bc5b93d84b1753b39928f8e14d870b81c))
* add compiler sidecar completion phases ([98bd0cd](https://github.com/daveymoores/carrick/commit/98bd0cd86f913e143e998b252d8a993c876369fc))
* add comprehensive context for remaining issues 4 and 5 ([9040bef](https://github.com/daveymoores/carrick/commit/9040befe1541a4cf08058273a1e9d5f87f5bba0f))
* add contributor guidelines for agents ([eee5932](https://github.com/daveymoores/carrick/commit/eee5932cc5c88ded4e33083736c8e4fddac3924b))
* Add critical warning about not hybridizing analysis flows ([38a4b7f](https://github.com/daveymoores/carrick/commit/38a4b7f03d17a5a03aa40b75cac3f54158ac9ad6))
* add next-steps research documents ([49226ee](https://github.com/daveymoores/carrick/commit/49226ee38098291907166f91778e85dd01243ea1))
* add single-file slicing plan ([62f1eb7](https://github.com/daveymoores/carrick/commit/62f1eb754b5083f1bd7600b8ee805eb4ef79dc5a))
* clarify env-var config suggestion issue ([52780b9](https://github.com/daveymoores/carrick/commit/52780b93a38e37067cd6ce46ca8f12589ffc1bf9))
* clarify legacy code removal ([97afe89](https://github.com/daveymoores/carrick/commit/97afe89e80ef959fe7655d8087eb00f4f39c9bed))
* document context-first type checking flow ([d4ebe20](https://github.com/daveymoores/carrick/commit/d4ebe20f5b131c35d1c4e0c75f2c13fac79f22a2))
* explain manifest alias resolution gaps ([40e0ee3](https://github.com/daveymoores/carrick/commit/40e0ee38d65a2c4f4cc41d620d8f64410e10bd03))
* improving logging ([a1efd0e](https://github.com/daveymoores/carrick/commit/a1efd0e04d9ca1e21222db657942ecf2e5e99919))
* **phase4.2:** update documentation for compiler sidecar architecture ([1e6a65b](https://github.com/daveymoores/carrick/commit/1e6a65b77b3eba062a4f3ae73666cca8d607d0b2))
* refine Compiler Sidecar architecture based on practical concerns ([acd79c9](https://github.com/daveymoores/carrick/commit/acd79c9a814a97adca990729797ae122713d2727))
* remove date from signup ([5bf6b16](https://github.com/daveymoores/carrick/commit/5bf6b163218ac3958af5b14832bac2029bf95f5a))
* remove heading from example ([931535c](https://github.com/daveymoores/carrick/commit/931535cad88039cd2307329fa53394669306a4cb))
* remove summary files ([8d255b2](https://github.com/daveymoores/carrick/commit/8d255b27e780dc6bf09b07cf9e1d4126709683f7))
* restore research documentation, tests, and analysis from main branch ([71fc90f](https://github.com/daveymoores/carrick/commit/71fc90fbf7e80011586650f3c5ee1646733b1762))
* simplify .thoughts top-level ([0baa952](https://github.com/daveymoores/carrick/commit/0baa952f5cabaf9c15d7ab29f3244e25bfbebb15))
* typo ([9327468](https://github.com/daveymoores/carrick/commit/9327468cf5f60f4f022fa1a267593a8adeac9056))
* update analysis report with mount graph fix status ([09c8ff2](https://github.com/daveymoores/carrick/commit/09c8ff26477e48f1aed8fa0e04126d3186e51246))
* update comment ([64c01a5](https://github.com/daveymoores/carrick/commit/64c01a5bd493de2be327b3fb130a5ff2d5a71303))
* update readme ([dfeed48](https://github.com/daveymoores/carrick/commit/dfeed48844e9f5f93bec0dee8f6a55173267a4fd))
* update readme ([6767cca](https://github.com/daveymoores/carrick/commit/6767ccab190610c4df312be5b8f140b6c7265af2))
* update readme ([0f426de](https://github.com/daveymoores/carrick/commit/0f426de281ab6145204ad59fa70066812d120dc0))
* update readme ([1267cd8](https://github.com/daveymoores/carrick/commit/1267cd8ab6cac1b6aa302f068482a5e6cb1a3213))
* update readme ([4b685e1](https://github.com/daveymoores/carrick/commit/4b685e1324e4b3ab2db4b69d4c94141a8a290e76))
* update readme with correct installation instructions ([57d1927](https://github.com/daveymoores/carrick/commit/57d1927bcec342e94ad311586a795b60f56b913c))
* update remaining_issues_analysis with current state of Issue 7 ([757667d](https://github.com/daveymoores/carrick/commit/757667dabe47aba8fb760d42cbe48129c050af1d))


### CI/CD

* fix broken test refs, bundle sidecar, add release-please ([a398965](https://github.com/daveymoores/carrick/commit/a398965226211158d2e47acdee507a698f8c0517))
* remove unnecessary ANTHROPIC_API_KEY - tests run in mock mode ([9367c1d](https://github.com/daveymoores/carrick/commit/9367c1d66ef519ae11d4c50d9b9992f08e5737e0))
* update workflow for new test structure ([34864f4](https://github.com/daveymoores/carrick/commit/34864f4b6a06c141873d7b0158993582634798aa))
