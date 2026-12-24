import React from 'react';
import {Composition} from 'remotion';
import {KakaoDemo} from './scenes/KakaoDemo';

export const RemotionRoot = () => <>
  <Composition id="KakaoDemoLight" component={KakaoDemo} width={1280} height={720} fps={30} durationInFrames={1200} defaultProps={{dark: false}} />
  <Composition id="KakaoDemoDark" component={KakaoDemo} width={1280} height={720} fps={30} durationInFrames={1200} defaultProps={{dark: true}} />
</>;
