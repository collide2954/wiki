-- D385, D386, D387, D70: the revisions of S5. The table is partitioned by
-- wiki and then by year. The text is a zstd frame. Each row has a public
-- identifier from UUIDv7 and the summary of its save. No installation
-- exists yet, so the table of S1 and its rows go.
drop table revisions;
drop function revisions_append_only();

create table revisions (
    wiki bigint not null default 1,
    id bigint generated always as identity,
    public_id uuid not null default uuidv7(),
    title text not null check (length(title) between 1 and 255),
    -- The text as one zstd frame. `dictionary` names the shared
    -- dictionary of the frame; 0 is none.
    body bytea not null,
    dictionary integer not null default 0,
    size integer not null check (size >= 0),
    summary text not null default '' check (length(summary) <= 500),
    saved_at timestamptz not null default now(),
    primary key (wiki, saved_at, id)
) partition by list (wiki);

create table revisions_wiki_1 partition of revisions
    for values in (1) partition by range (saved_at);
create table revisions_other_wikis partition of revisions default;

create table revisions_wiki_1_2026 partition of revisions_wiki_1
    for values from ('2026-01-01 00:00:00+00') to ('2027-01-01 00:00:00+00');
create table revisions_wiki_1_2027 partition of revisions_wiki_1
    for values from ('2027-01-01 00:00:00+00') to ('2028-01-01 00:00:00+00');
create table revisions_wiki_1_2028 partition of revisions_wiki_1
    for values from ('2028-01-01 00:00:00+00') to ('2029-01-01 00:00:00+00');
create table revisions_wiki_1_other_years partition of revisions_wiki_1 default;

create index revisions_title_id on revisions (wiki, title, id desc);
create index revisions_public_id on revisions (wiki, public_id);

-- D4: a revision is never changed or deleted. The row trigger goes to each
-- partition, also to a partition made later. A truncate trigger is per
-- table, so each table gets one.
create function revisions_append_only() returns trigger language plpgsql as $$
begin
    raise exception 'revisions are append-only';
end;
$$;

create trigger revisions_append_only_rows
    before update or delete on revisions
    for each row execute function revisions_append_only();

do $$
declare
    t regclass;
begin
    for t in
        select 'revisions'::regclass
        union all
        select relid from pg_partition_tree('revisions') where relid <> 'revisions'::regclass
    loop
        execute format(
            'create trigger revisions_append_only_truncate before truncate on %s '
            'for each statement execute function revisions_append_only()', t);
    end loop;
end;
$$;
