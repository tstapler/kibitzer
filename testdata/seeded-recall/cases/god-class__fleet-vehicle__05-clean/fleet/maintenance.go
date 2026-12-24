package fleet

type Maintenance struct {
	lastService, serviceEvery float64
	faults                    []string
}

func (m *Maintenance) ServiceDue(odometer float64) bool {
	return odometer-m.lastService >= m.serviceEvery
}
func (m *Maintenance) Serviced(odometer float64) { m.lastService = odometer; m.faults = nil }
func (m *Maintenance) Fault(c string)            { m.faults = append(m.faults, c) }
func (m *Maintenance) Grounded() bool            { return len(m.faults) > 2 }
