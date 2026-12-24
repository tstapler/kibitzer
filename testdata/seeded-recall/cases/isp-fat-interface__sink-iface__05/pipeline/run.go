package pipeline

import "m/export"

func Run(e export.Exporter, recs []string) error {
	for _, r := range recs {
		if err := e.Emit(r); err != nil {
			return err
		}
	}
	return nil
}
