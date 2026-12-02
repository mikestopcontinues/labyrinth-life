// import

import { degToRad, pointAngle, type Point } from './geometry';

// types

export type PathCommands = {
  moveTo: ['M', number, number];
  moveBy: ['m', number, number];

  lineTo: ['L', number, number];
  lineBy: ['l', number, number];

  horizontalLineTo: ['H', number];
  horizontalLineBy: ['h', number];

  verticalLineTo: ['V', number];
  verticalLineBy: ['v', number];

  cubicBezierCurveTo: ['C', number, number, number, number, number, number];
  cubicBezierCurveBy: ['c', number, number, number, number, number, number];

  smoothCubicBezierCurveTo: ['S', number, number, number, number];
  smoothCubicBezierCurveBy: ['s', number, number, number, number];

  quadraticBezierCurveTo: ['Q', number, number, number, number];
  quadraticBezierCurveBy: ['q', number, number, number, number];

  smoothQuadraticBezierCurveTo: ['T', number, number];
  smoothQuadraticBezierCurveBy: ['t', number, number];

  ellipticalArcCurveTo: ['A', number, number, number, number, number, number, number];
  ellipticalArcCurveBy: ['a', number, number, number, number, number, number, number];

  closePath: ['Z'];
  closePathAlias: ['z'];
};

export type PathCommand = PathCommands[keyof PathCommands];

type CloseCommands = Pick<PathCommands, 'closePath' | 'closePathAlias'>;
type CloseCommand = CloseCommands[keyof CloseCommands];

type OpenCommands = Omit<PathCommands, 'closePath' | 'closePathAlias'>;
type OpenCommand = OpenCommands[keyof OpenCommands];

// fns

const cloneCommand = (cmd: PathCommand): PathCommand => {
  switch (cmd[0]) {
    case 'Z':
    case 'z':
      return [cmd[0]];
    case 'H':
    case 'h':
    case 'V':
    case 'v':
      return [cmd[0], cmd[1]];
    case 'M':
    case 'm':
    case 'L':
    case 'l':
    case 'T':
    case 't':
      return [cmd[0], cmd[1], cmd[2]];
    case 'S':
    case 's':
    case 'Q':
    case 'q':
      return [cmd[0], cmd[1], cmd[2], cmd[3], cmd[4]];
    case 'C':
    case 'c':
      return [cmd[0], cmd[1], cmd[2], cmd[3], cmd[4], cmd[5], cmd[6]];
    case 'A':
    case 'a':
      return [cmd[0], cmd[1], cmd[2], cmd[3], cmd[4], cmd[5], cmd[6], cmd[7]];
    default: {
      const exhaustive: never = cmd;
      throw new Error(`Unsupported path command: ${String(exhaustive)}`);
    }
  }
};

const isRelativeCommand = (letter: PathCommand[0]): boolean => {
  return letter >= 'a' && letter <= 'z' && letter !== 'z';
};

// class

export class SvgPath {
  private path: PathCommand[] = [];
  private point: Point = [0, 0];
  private angle = 0;

  constructor(path: readonly PathCommand[] = []) {
    for (const cmd of path) {
      this.path.push(cloneCommand(cmd));
      this.update();
    }
  }

  toString(): string {
    return this.path.map((cmd) => cmd.join(' ')).join(' ');
  }

  toJson(): string {
    return JSON.stringify(this.path.map((cmd) => cmd.join(' ')));
  }

  toArray(): PathCommand[] {
    return this.path.map(cloneCommand);
  }

  clone(): SvgPath {
    return new SvgPath(this.toArray());
  }

  /* manage angle */

  private update(): void {
    const cmd = this.path[this.path.length - 1]!;
    const prev = this.path[this.path.length - 2];

    if (!prev) {
      if (cmd[0] !== 'M' && cmd[0] !== 'm') {
        throw new Error('Must start with move command');
      }

      this.angle = 0;
      this.point = [cmd[1], cmd[2]];
      return;
    }

    const prevP = this.point;
    const cmdP = this.getCommandPoint(cmd);
    const addP: Point = isRelativeCommand(cmd[0]) ? prevP : [0, 0];

    this.point = [addP[0] + cmdP[0], addP[1] + cmdP[1]];
    this.angle = pointAngle(prevP, this.point);
  }

  private getCommandPoint(cmd: PathCommand): Point {
    const flat = this.isCloseCommand(cmd) ? this.matchClosePoint(cmd) : cmd;

    switch (flat[0]) {
      case 'M':
      case 'm':
      case 'L':
      case 'l':
      case 'T':
      case 't':
        return [flat[1], flat[2]];

      case 'S':
      case 's':
      case 'Q':
      case 'q':
        return [flat[3], flat[4]];

      case 'C':
      case 'c':
        return [flat[5], flat[6]];

      case 'A':
      case 'a':
        return [flat[6], flat[7]];

      case 'H':
        return [flat[1], this.point[1]];
      case 'h':
        return [flat[1], 0];

      case 'V':
        return [this.point[0], flat[1]];
      case 'v':
        return [0, flat[1]];
      default: {
        const exhaustive: never = flat;
        throw new Error(`Unsupported path command: ${String(exhaustive)}`);
      }
    }
  }

  private isCloseCommand(cmd: PathCommand): cmd is CloseCommand {
    return cmd[0] === 'Z' || cmd[0] === 'z';
  }

  private matchClosePoint(closeCmd: CloseCommand): OpenCommand {
    const start = this.path.indexOf(closeCmd) - 1;

    for (let i = start; i >= 0; i--) {
      const candidate = this.path[i]!;
      if (candidate[0] === 'Z' || candidate[0] === 'z') continue;

      const prev = this.path[i - 1];
      if (prev && prev[0] !== 'Z' && prev[0] !== 'z') continue;

      return candidate;
    }

    throw new Error('No matching point found');
  }

  /* basic methods */

  moveTo(x: number, y: number): this {
    this.path.push(['M', x, y]);
    this.update();
    return this;
  }

  moveBy(x: number, y: number): this {
    this.path.push(['m', x, y]);
    this.update();
    return this;
  }

  lineTo(x: number, y: number): this {
    this.path.push(['L', x, y]);
    this.update();
    return this;
  }

  lineBy(x: number, y: number): this {
    this.path.push(['l', x, y]);
    this.update();
    return this;
  }

  horizontalLineTo(x: number): this {
    this.path.push(['H', x]);
    this.update();
    return this;
  }

  horizontalLineBy(x: number): this {
    this.path.push(['h', x]);
    this.update();
    return this;
  }

  verticalLineTo(y: number): this {
    this.path.push(['V', y]);
    this.update();
    return this;
  }

  verticalLineBy(y: number): this {
    this.path.push(['v', y]);
    this.update();
    return this;
  }

  cubicBezierCurveTo(x1: number, y1: number, x2: number, y2: number, x: number, y: number): this {
    this.path.push(['C', x1, y1, x2, y2, x, y]);
    this.update();
    return this;
  }

  cubicBezierCurveBy(x1: number, y1: number, x2: number, y2: number, x: number, y: number): this {
    this.path.push(['c', x1, y1, x2, y2, x, y]);
    this.update();
    return this;
  }

  smoothCubicBezierCurveTo(x2: number, y2: number, x: number, y: number): this {
    this.path.push(['S', x2, y2, x, y]);
    this.update();
    return this;
  }

  smoothCubicBezierCurveBy(x2: number, y2: number, x: number, y: number): this {
    this.path.push(['s', x2, y2, x, y]);
    this.update();
    return this;
  }

  quadraticBezierCurveTo(x1: number, y1: number, x: number, y: number): this {
    this.path.push(['Q', x1, y1, x, y]);
    this.update();
    return this;
  }

  quadraticBezierCurveBy(x1: number, y1: number, x: number, y: number): this {
    this.path.push(['q', x1, y1, x, y]);
    this.update();
    return this;
  }

  smoothQuadraticBezierCurveTo(x: number, y: number): this {
    this.path.push(['T', x, y]);
    this.update();
    return this;
  }

  smoothQuadraticBezierCurveBy(x: number, y: number): this {
    this.path.push(['t', x, y]);
    this.update();
    return this;
  }

  ellipticalArcCurveTo(
    rx: number,
    ry: number,
    xAxisRotation: number,
    largeArcFlag: number,
    sweepFlag: number,
    x: number,
    y: number,
  ): this {
    this.path.push(['A', rx, ry, xAxisRotation, largeArcFlag, sweepFlag, x, y]);
    this.update();
    return this;
  }

  ellipticalArcCurveBy(
    rx: number,
    ry: number,
    xAxisRotation: number,
    largeArcFlag: number,
    sweepFlag: number,
    x: number,
    y: number,
  ): this {
    this.path.push(['a', rx, ry, xAxisRotation, largeArcFlag, sweepFlag, x, y]);
    this.update();
    return this;
  }

  closePath(): this {
    this.path.push(['Z']);
    this.update();
    return this;
  }

  /* advanced methods */

  moveByAngle(angle: number, distance: number): this {
    return this.moveBy(Math.cos(degToRad(angle)) * distance, Math.sin(degToRad(angle)) * distance);
  }

  lineByAngle(angle: number, distance: number): this {
    return this.lineBy(Math.cos(degToRad(angle)) * distance, Math.sin(degToRad(angle)) * distance);
  }

  moveByTurn(angle: number, distance: number): this {
    return this.moveByAngle(this.angle + (angle % 360), distance);
  }

  lineByTurn(angle: number, distance: number): this {
    return this.lineByAngle(this.angle + (angle % 360), distance);
  }

  moveByToward(x: number, y: number, distance: number): this {
    return this.moveByAngle(pointAngle(this.point, [x, y]), distance);
  }

  lineByToward(x: number, y: number, distance: number): this {
    return this.lineByAngle(pointAngle(this.point, [x, y]), distance);
  }
}
