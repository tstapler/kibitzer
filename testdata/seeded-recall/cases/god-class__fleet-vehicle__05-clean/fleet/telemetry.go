package fleet

type Telemetry struct{ odometer, fuel float64 }

func (t *Telemetry) Drive(km float64) { t.odometer += km; t.fuel -= km / 12 }
func (t *Telemetry) Refuel(l float64) { t.fuel += l }
func (t *Telemetry) Range() float64   { return t.fuel * 12 }
