import '../index.css'
import { MeetingsApp } from '../meetings/MeetingsApp'
import { bootstrapMirror } from './mirrorBootstrap'

bootstrapMirror(['settings', 'meetings', 'meetingSession', 'models', 'downloads'], () => <MeetingsApp />)
