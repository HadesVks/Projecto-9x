import React from "react";
import { Composition } from "remotion";
import { DynamicShort, JobSpec } from "./DynamicShort";
import {
  DEFAULT_SUSPENSE_PROPS,
  SuspenseCliffhangerCard,
  SuspenseHookIntro,
  SuspensePackProps,
} from "./SuspensePack";
import jobJson from "./job.json";

const job = jobJson as unknown as JobSpec;

const clampFps = (fps: unknown): number => {
  const n = Math.round(Number(fps) || 30);
  return Math.max(15, Math.min(60, n));
};

const clampFrames = (sec: unknown, defaultSec: number, fps: number): number => {
  const s = Number(sec);
  const validSec = Number.isFinite(s) && s > 0.5 ? Math.min(15, s) : defaultSec;
  return Math.max(15, Math.round(validSec * fps));
};

export const RemotionRoot: React.FC = () => (
  <>
    <Composition
      id="RemotionAIStudio"
      component={DynamicShort}
      durationInFrames={Math.max(90, job.totalFrames || 900)}
      fps={job.fps || 30}
      width={1080}
      height={1920}
      defaultProps={{ job }}
    />
    <Composition
      id="SuspenseHookIntro"
      component={SuspenseHookIntro}
      durationInFrames={84}
      fps={30}
      width={1080}
      height={1920}
      defaultProps={DEFAULT_SUSPENSE_PROPS}
      calculateMetadata={({ props }) => {
        const fps = clampFps(props.fps);
        return {
          fps,
          durationInFrames: clampFrames(props.introSec, 2.8, fps),
        };
      }}
    />
    <Composition
      id="SuspenseCliffhangerCard"
      component={SuspenseCliffhangerCard}
      durationInFrames={60}
      fps={30}
      width={1080}
      height={1920}
      defaultProps={DEFAULT_SUSPENSE_PROPS}
      calculateMetadata={({ props }) => {
        const fps = clampFps(props.fps);
        return {
          fps,
          durationInFrames: clampFrames(props.outroSec, 2.0, fps),
        };
      }}
    />
  </>
);
