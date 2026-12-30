import { Component, type ReactNode, type ErrorInfo } from 'react'
import { logger } from '../shared/logger'
import { ErrorScreen } from '../shared/ui/ErrorScreen'

interface Props {
  children: ReactNode
  /** Shown instead of the usual screen; `reset` clears the error and renders the children again. */
  fallback?: (reset: () => void) => ReactNode
}

interface State {
  hasError: boolean
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { hasError: false }

  static getDerivedStateFromError(): State {
    return { hasError: true }
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    logger.error(`ErrorBoundary caught: ${error.message}`, { stack: error.stack, componentStack: info.componentStack })
  }

  reset = () => { this.setState({ hasError: false }) }

  render() {
    if (this.state.hasError) {
      if (this.props.fallback) return this.props.fallback(this.reset)
      return (
        <ErrorScreen title="Something went wrong" message="This section ran into an unexpected error. You can try loading it again." retry={this.reset} />
      )
    }
    return this.props.children
  }
}
