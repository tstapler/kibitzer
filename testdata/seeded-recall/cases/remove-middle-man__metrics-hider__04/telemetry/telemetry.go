package telemetry

import "m/metrics"

type Telemetry struct{ reg *metrics.Registry }

func New() *Telemetry { return &Telemetry{reg: metrics.NewRegistry()} }

func (t *Telemetry) Inc(name string)       { t.reg.Inc(name) }
func (t *Telemetry) Count(name string) int { return t.reg.Count(name) }
func (t *Telemetry) Names() []string       { return t.reg.Names() }
