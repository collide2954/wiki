-- D4: each save adds a row. A row is never changed or deleted.
create table revisions (
    id bigint generated always as identity primary key,
    title text not null check (length(title) between 1 and 255),
    body text not null,
    saved_at timestamptz not null default now()
);

create index revisions_title_id on revisions (title, id desc);

create function revisions_append_only() returns trigger language plpgsql as $$
begin
    raise exception 'revisions are append-only';
end;
$$;

create trigger revisions_append_only
    before update or delete or truncate on revisions
    for each statement execute function revisions_append_only();
