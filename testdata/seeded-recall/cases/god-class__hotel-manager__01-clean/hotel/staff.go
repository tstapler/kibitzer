package hotel

type Staff struct {
	cleaners, porters, managers []string
	shiftStart, shiftEnd        int
}

func (s *Staff) HireCleaner(n string) { s.cleaners = append(s.cleaners, n) }
func (s *Staff) HirePorter(n string)  { s.porters = append(s.porters, n) }
func (s *Staff) HireManager(n string) { s.managers = append(s.managers, n) }
func (s *Staff) OnShift(t int) bool   { return t >= s.shiftStart && t < s.shiftEnd }
func (s *Staff) Count() int           { return len(s.cleaners) + len(s.porters) + len(s.managers) }
