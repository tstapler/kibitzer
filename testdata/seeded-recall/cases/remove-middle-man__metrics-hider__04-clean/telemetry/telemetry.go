package telemetry

import "m/metrics"

func New() *metrics.Registry { return metrics.NewRegistry() }
