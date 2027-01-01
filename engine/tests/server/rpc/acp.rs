use super::*;
use v1::RpcMethod::*;

#[tokio::test]
async fn acp_app_links_filter_lists_and_binds_answers_to_the_pending_step() {
    let env = Env::start().await;
    let device = Device::owner(&env.harness).await;
    let (chat, bot) = env.chat(&device, "Worker").await;
    let (other, _) = env.chat(&device, "Also linked").await;
    let mut client = Client::connect(&device).await;
    let id:i64=sqlx::query_scalar("INSERT INTO croffle.acp_sessions (bot_id,chat_id,turn,device_id,node_id,worker_key,title,folder,task,manual,state,pending)
        VALUES ($1,$2,1,$3,99,'test-worker','Fix','shop','Check tests',true,'question','{\"id\":12,\"kind\":\"question\",\"text\":\"Which color?\"}') RETURNING id")
        .bind(bot).bind(chat).bind(device.number).fetch_one(&env.harness.pool).await.expect("worker");
    let mut live = Client::connect(&device).await;
    live.send(
        1,
        CALL_MS,
        Payload::Subscribe(v1::RpcSubscribe {
            after: 0,
            recent: true,
            rooms: false,
        }),
    )
    .await;
    live.subscribed(1).await;
    let filter = json!({"chat_id":other});
    let list = client.invoke(1, AcpList, Some(&filter)).await;
    assert_eq!(value(&list)["sessions"], json!([]));
    assert_eq!(
        client
            .invoke(2, AcpLink, Some(&json!({"id":id,"chat_id":other})))
            .await
            .status,
        200
    );
    let mut reads = BTreeSet::new();
    while !reads.contains(&(AcpList as i32)) || !reads.contains(&(AcpDetail as i32)) {
        if let Some(Payload::Changed(change)) = live.wire_next().await.payload {
            reads.extend(change.methods);
        }
    }
    live.close().await;
    let list = value(&client.invoke(3, AcpList, Some(&filter)).await);
    assert_eq!(list["sessions"][0]["needs_user"], true);
    assert_eq!(list["sessions"][0]["chat_id"], chat);
    assert_eq!(list["sessions"][0]["chats"], json!([other]));
    assert!(!list.to_string().contains("Which color?"));
    let detail = value(&client.invoke(4, AcpDetail, Some(&json!({"id":id}))).await);
    assert_eq!(detail["session"]["linked_chats"][0]["id"], other);
    assert_eq!(detail["session"]["pending"]["text"], "Which color?");
    // An app asks for none of this before it has read that the engine has it.
    let jobs = value(&client.invoke(8, JobsList, Some(&json!({}))).await);
    assert_eq!(jobs["acp"], true);
    let delegate = json!({"id":id,"request_id":12,"delegate":true});
    assert_eq!(
        client.invoke(9, AcpAnswer, Some(&delegate)).await.status,
        200
    );
    let detail = value(&client.invoke(10, AcpDetail, Some(&json!({"id":id}))).await);
    assert_eq!(detail["session"]["state"], "bot_question");
    sqlx::query("UPDATE croffle.acp_sessions SET state='question' WHERE id=$1")
        .bind(id)
        .execute(&env.harness.pool)
        .await
        .expect("back to the user");
    let answer = json!({"id":id,"request_id":12,"text":"blue"});
    assert_eq!(
        client.invoke(11, AcpAnswer, Some(&answer)).await.status,
        200
    );
    assert_eq!(
        client.invoke(12, AcpAnswer, Some(&answer)).await.status,
        409
    );
    assert_eq!(
        client
            .invoke(13, AcpStop, Some(&json!({"id":id})))
            .await
            .status,
        200
    );
    client.close().await;
    env.finish().await;
}
