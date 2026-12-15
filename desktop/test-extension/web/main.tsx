// The test binary's web entry: the app's own bootstrap plus the echo extension.
import { bootstrap } from '../../src/main';
import { echo } from './echo';

bootstrap([echo]);
