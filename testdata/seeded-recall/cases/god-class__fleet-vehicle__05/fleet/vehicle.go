package fleet

type Vehicle struct {
	ID             string
	odometer, fuel float64
	lastService    float64
	serviceEvery   float64
	faults         []string
	driver         string
	shifts         []string
	hoursToday     float64
}

func (v *Vehicle) Drive(km float64)   { v.odometer += km; v.fuel -= km / 12 }
func (v *Vehicle) Refuel(l float64)   { v.fuel += l }
func (v *Vehicle) Range() float64     { return v.fuel * 12 }
func (v *Vehicle) ServiceDue() bool   { return v.odometer-v.lastService >= v.serviceEvery }
func (v *Vehicle) Serviced()          { v.lastService = v.odometer; v.faults = nil }
func (v *Vehicle) Fault(c string)     { v.faults = append(v.faults, c) }
func (v *Vehicle) Grounded() bool     { return len(v.faults) > 2 }
func (v *Vehicle) Assign(d string)    { v.driver = d; v.shifts = append(v.shifts, d) }
func (v *Vehicle) Unassign()          { v.driver = "" }
func (v *Vehicle) LogHours(h float64) { v.hoursToday += h }
func (v *Vehicle) Overtime() bool     { return v.hoursToday > 10 }
func (v *Vehicle) DriverCount() int   { return len(v.shifts) }
