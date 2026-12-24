package report

func SummarizeRefunds(rows []Row) Summary {
	var s Summary
	for _, r := range rows {
		if r.Status != "ok" {
			s.Skipped++
			continue
		}
		s.Count++
		s.Total += r.Amount
		if r.Amount > s.Max {
			s.Max = r.Amount
		}
	}
	if s.Count > 0 {
		s.Mean = s.Total / float64(s.Count)
	}
	return s
}
