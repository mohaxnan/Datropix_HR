-- T-0106 THROWAWAY proof, never merge: a SECURITY DEFINER function that is NOT in SYSTEM_FUNCTIONS.md
-- and has no search_path. The isolation suite (I-COV-3) must go red on it.
CREATE FUNCTION public.tmp_t0106_planted_definer() RETURNS integer
LANGUAGE sql SECURITY DEFINER
AS $$ SELECT 1 $$;
